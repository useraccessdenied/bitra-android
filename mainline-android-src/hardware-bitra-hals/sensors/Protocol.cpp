// SPDX-License-Identifier: Apache-2.0
// SSC service 400. See libssc ssc-common.proto, ssc-sensor-*.proto and
// iio-sensor-proxy-rs/crates/ssc. Only the messages used by bitra are supported.
#include "Protocol.h"

#include <algorithm>
#include <cmath>
#include <cstring>

namespace ssc {
using Bytes = std::string_view;
namespace {
struct Writer {
    std::string buf;
    void byte(uint8_t v) { buf.push_back(static_cast<char>(v)); }
    void le(uint64_t v, unsigned n) {
        while (n--) {
            byte(v);
            v >>= 8;
        }
    }
    void varint(size_t v) {
        while (v >= 128) {
            byte(v | 128);
            v >>= 7;
        }
        byte(v);
    }
    void bytes(unsigned field, Bytes data) {
        byte(field * 8 + 2);
        varint(data.size());
        buf.append(data);
    }
    void number(unsigned field, unsigned value) {
        byte(field * 8);
        varint(value);
    }
};

uint64_t le(Bytes bytes) {
    uint64_t value = 0;
    for (size_t i = 0; i < bytes.size(); ++i) value |= uint64_t(uint8_t(bytes[i])) << (i * 8);
    return value;
}

bool varint(Bytes& b, uint64_t& value) {
    value = 0;
    for (unsigned shift = 0; shift < 64 && !b.empty(); shift += 7) {
        uint8_t byte = b.front();
        b.remove_prefix(1);
        if (shift == 63 && byte > 1) return false;
        value |= uint64_t(byte & 127) << shift;
        if (byte < 128) return true;
    }
    return false;
}

struct Field {
    uint64_t key = 0, value = 0;
    Bytes bytes;
};

// Decode one message at a time. Nesting is bounded by the caller's schema.
template <typename Visit>
bool fields(Bytes b, Visit visit) {
    while (!b.empty()) {
        Field f;
        if (!varint(b, f.key) || f.key < 8 || f.key > UINT32_MAX) return false;
        unsigned wire = f.key & 7;
        if (wire == 0) {
            if (!varint(b, f.value)) return false;
        } else {
            uint64_t n = 0;
            if (wire == 1)
                n = 8;
            else if (wire == 5)
                n = 4;
            else if (wire != 2 || !varint(b, n))
                return false;
            if (n > b.size()) return false;
            f.bytes = b.substr(0, n);
            b.remove_prefix(n);
            if (wire != 2) f.value = le(f.bytes);
        }
        if (!visit(f)) return false;
    }
    return true;
}

bool parseUid(Bytes b, Uid& uid) {
    bool low = false, high = false;
    return fields(b,
                  [&](Field f) {
                      if (f.key == 9) {
                          uid.low = f.value;
                          low = true;
                      }
                      if (f.key == 17) {
                          uid.high = f.value;
                          high = true;
                      }
                      return true;
                  }) &&
           low && high && uid;
}

bool report(Bytes b, std::vector<Event>& events) {
    Uid uid;
    if (!fields(b,
                [&](Field f) {
                    if (f.key == 10) return parseUid(f.bytes, uid);
                    if (f.key != 18) return true;
                    Event ev;
                    if (!fields(f.bytes,
                                [&](Field item) {
                                    if (item.key == 13) ev.id = item.value;
                                    if (item.key == 17) ev.ticks = item.value;
                                    if (item.key == 26) ev.payload = item.bytes;
                                    return true;
                                }) ||
                        !ev.id)
                        return false;
                    events.push_back(ev);
                    return true;
                }) ||
        !uid || events.empty())
        return false;
    for (auto& ev : events) ev.uid = uid;
    return true;
}
}  // namespace

std::string request(uint16_t txn, Uid uid, Message msg, bool wake, float hz, Bytes name) {
    Writer id, config, payload, body, client, qmi;
    id.byte(9);
    id.le(uid.low, 8);
    id.byte(17);
    id.le(uid.high, 8);
    config.number(1, 1);             // APSS
    config.number(2, wake ? 0 : 1);  // SNS_CLIENT_DELIVERY_{WAKEUP,NO_WAKEUP}
    uint32_t wireId = msg;
    if (msg == ConfigureStationary || msg == ConfigureMotion) {
        wireId = 512;  // sns_psmd_config, not a SUID lookup
        payload.number(1, msg == ConfigureMotion ? 1 : 0);
    } else if (msg == Lookup) {
        if (name.empty() || name.size() > 128) return {};
        payload.bytes(1, name);
        payload.number(2, 0);  // no updates
        payload.number(3, 1);  // default sensor
    } else if (msg == Attributes) {
        payload.number(2, 0);
    } else if (msg == Continuous) {
        uint32_t bits;
        memcpy(&bits, &hz, sizeof(bits));
        payload.byte(13);
        payload.le(bits, 4);
    }
    if (!payload.buf.empty()) body.bytes(2, payload.buf);
    client.bytes(1, id.buf);
    client.byte(21);
    client.le(wireId, 4);
    client.bytes(3, config.buf);
    client.bytes(4, body.buf);

    size_t n = client.buf.size();
    qmi.byte(0);
    qmi.le(txn, 2);
    qmi.le(0x20, 2);
    qmi.le(n + 9, 2);
    qmi.byte(1);
    qmi.le(n + 2, 2);
    qmi.le(n, 2);
    qmi.buf += client.buf;
    qmi.byte(0x10);
    qmi.le(1, 2);
    qmi.byte(1);  // allow large reports
    return qmi.buf;
}

Result decode(Bytes packet, std::vector<Event>& events, uint16_t* responseTxn) {
    if (responseTxn) *responseTxn = 0;
    events.clear();
    if (packet.size() < 7 || le(packet.substr(5, 2)) != packet.size() - 7) return Result::Invalid;
    auto id = le(packet.substr(3, 2));
    bool response = packet[0] == 2 && id == 0x20;
    if (!response && !(packet[0] == 4 && (id == 0x21 || id == 0x22))) return Result::Invalid;
    const auto txn = le(packet.substr(1, 2));
    packet.remove_prefix(7);
    Bytes data;
    while (!packet.empty()) {
        if (packet.size() < 3) return Result::Invalid;
        unsigned type = uint8_t(packet[0]);
        size_t n = le(packet.substr(1, 2));
        packet.remove_prefix(3);
        if (n > packet.size()) return Result::Invalid;
        if (type == 2) data = packet.substr(0, n);
        packet.remove_prefix(n);
    }
    if (response) {
        if (data.size() != 4) return Result::Invalid;
        if (responseTxn) *responseTxn = txn;
        return le(data.substr(0, 2)) ? Result::Rejected : Result::Ok;
    }
    if (data.size() < 2 || le(data.substr(0, 2)) != data.size() - 2 ||
        !report(data.substr(2), events)) {
        events.clear();
        return Result::Invalid;
    }
    return Result::Ok;
}

bool found(Bytes payload, Bytes& name, Uid& uid) {
    name = {};
    uid = {};
    return fields(payload,
                  [&](Field f) {
                      if (f.key == 10) {
                          name = f.bytes;
                          if (!name.empty() && name.back() == 0) name.remove_suffix(1);
                      }
                      return f.key != 18 || uid || parseUid(f.bytes, uid);
                  }) &&
           !name.empty() && uid;
}

bool available(Bytes payload) {
    bool ready = false;
    return fields(payload,
                  [&](Field attr) {
                      if (attr.key != 10) return true;
                      uint64_t id = 0;
                      Bytes values;
                      if (!fields(attr.bytes, [&](Field f) {
                              if (f.key == 8) id = f.value;
                              if (f.key == 18) values = f.bytes;
                              return true;
                          }))
                          return false;
                      if (id != 3) return true;  // SNS_STD_SENSOR_ATTRID_AVAILABLE
                      return fields(values, [&](Field element) {
                          return element.key != 10 || fields(element.bytes, [&](Field v) {
                                     if (v.key == 40) ready = v.value == 1;
                                     return true;
                                 });
                      });
                  }) &&
           ready;
}

namespace {
bool number(Bytes payload, uint32_t& value) {
    bool seen = false;
    return fields(payload,
                  [&](Field f) {
                      if ((f.key >> 3) != 1) return true;
                      if (seen || f.key != 8 || f.value > UINT32_MAX) return false;
                      value = f.value;
                      seen = true;
                      return true;
                  }) &&
           seen;
}

// Standard sensor and calibration events share repeated float field 1.
// Decode both packed and unpacked encodings, even if mixed in a report.
struct Floats {
    std::array<float, 6> data{};
    size_t n = 0;
    int accuracy = 0;
    bool read(const Event& ev) {
        return fields(ev.payload,
                      [&](Field f) {
                          if (f.key == (ev.id == Calibration ? 32u : 16u)) {
                              if (f.value > 3) return false;
                              accuracy = f.value;
                          }
                          if ((f.key >> 3) != 1) return true;
                          if ((f.key != 10 && f.key != 13) || f.bytes.size() % 4) return false;
                          while (!f.bytes.empty()) {
                              float v;
                              memcpy(&v, f.bytes.data(), 4);  // little-endian arm64
                              if (!std::isfinite(v)) return false;
                              if (n < data.size()) data[n] = v;
                              ++n;
                              f.bytes.remove_prefix(4);
                          }
                          return true;
                      }) &&
               n > 0;
    }
};

// Legacy Android azimuth, pitch and clockwise roll in degrees. Express
// the SSC quaternion in the same convention as OrientationSensor.cpp.
void angles(Value& v) {
    const auto [x, y, z] = v.xyz;
    const float w = v.w;
    constexpr float deg = 57.295779513f;
    float az = std::atan2(-2 * (x * y + z * w), 1 - 2 * (y * y + z * z)) * deg;
    v.xyz = {az < 0 ? az + 360 : az,
             std::atan2(-2 * (y * z + x * w), 1 - 2 * (x * x + y * y)) * deg,
             std::asin(std::clamp(2 * (x * z - y * w), -1.f, 1.f)) * deg};
}
}  // namespace

bool calibration(const Event& event, Value& out) {
    Floats f;
    if (event.id != Calibration || !f.read(event) || f.n != 3) return false;
    out = {};
    std::copy_n(f.data.begin(), 3, out.xyz.begin());
    out.accuracy = f.accuracy;
    return true;
}

bool StepCounter::update(const Event& event, Value& out) {
    uint32_t raw;
    if ((event.id != StepConfig && event.id != StepEvent) || !number(event.payload, raw))
        return false;
    if (event.id == StepConfig && previous) return false;
    if (previous) {
        if (raw == *previous) return false;
        if (raw < *previous && !(*previous > 0xffff0000u && raw < 0x10000u)) {
            previous = raw;  // DSP restarted. Never decrement or invent a wrap.
            return false;
        }
        const uint32_t delta = raw - *previous;  // unsigned wrap
        if (total > INT64_MAX - delta) return false;
        total += delta;
    }
    previous = raw;
    out = {};
    out.steps = total;
    return true;
}

bool sample(const Event& event, size_t i, Value& out, const Value* bias) {
    out = {};
    uint32_t code;
    switch (i) {
        case Prox:
            if (event.id != Proximity || !number(event.payload, code) || code > 1) return false;
            out.xyz[0] = code ? 0.f : 5.f;
            return true;
        case Device:
        case DeviceWake:
            // Oplus code 4 means flat. Android permits only the four rotations.
            if (event.id != OrientationEvent || !number(event.payload, code) || code > 3)
                return false;
            out.xyz[0] = code;
            return true;
        case Detector:
            if (event.id != StepEvent || !number(event.payload, code)) return false;
            out.xyz[0] = 1;
            return true;
        case Significant:
        case Stationary:
        case Motion:
            // PSMD event 768 shares its number with a SUID discovery event.
            if (event.id != (i == Significant ? SignificantEvent : PsmdEvent) ||
                !fields(event.payload, [](Field) { return true; }))
                return false;
            out.xyz[0] = 1;
            return true;
    }

    Floats f;
    if (event.id != Measurement || !f.read(event)) return false;
    out.accuracy = f.accuracy;
    auto& d = f.data;
    switch (i) {
        case Light:
            out.xyz[0] = d[0];  // lux, ignore raw channel
            return true;
        case Rear:
            if (f.n < 2) return false;
            out.xyz = {d[0], d[1], 0};
            return true;
        case Pickup:
        case Glance:
            if (d[0] <= 0) return false;
            out.xyz[0] = 1;  // including Oplus glance code 2
            return true;
        case Gravity:
        case Linear:
            if (f.n != 6) return false;
            std::copy_n(d.begin() + (i == Linear ? 3 : 0), 3, out.xyz.begin());
            return true;
        case Rotation:
        case Game:
        case Geomag:
        case Orientation: {
            if (f.n != 4 && !(f.n == 5 && (i == Rotation || i == Geomag))) return false;
            float norm = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] + d[3] * d[3];
            if (std::abs(norm - 1) > 0.01f) return false;
            out.xyz = {d[0], d[1], d[2]};
            out.w = d[3];
            if (f.n == 5 && d[4] > 0 && d[4] <= 6.28318531f) out.heading = d[4];
            if (i == Orientation) angles(out);
            return true;
        }
        case Accel:
        case Gyro:
        case Mag:
        case AccelRaw:
        case GyroRaw:
        case MagRaw:
            if (f.n != 3) return false;
            // SMEM 130 already selects Android axes, m/s², rad/s and µT.
            std::copy_n(d.begin(), 3, out.xyz.begin());
            if (bias) {
                out.bias = bias->xyz;
                out.accuracy = bias->accuracy;
                if (i == Accel || i == Gyro || i == Mag)
                    for (size_t a = 0; a < 3; ++a) out.xyz[a] -= out.bias[a];
            } else if (i == Gyro || i == Mag) {
                out.accuracy = 0;
            }
            return true;
        default:
            return false;
    }
}
}  // namespace ssc
