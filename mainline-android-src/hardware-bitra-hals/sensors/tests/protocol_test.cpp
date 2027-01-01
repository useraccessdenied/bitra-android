// SPDX-License-Identifier: Apache-2.0
#include "../Protocol.h"

#include <cassert>
#include <cmath>
#include <initializer_list>
#include <string>

using namespace std::string_literals;
using namespace ssc;

// Wire fixtures independent of the production encoder.
static std::string floats(std::initializer_list<float> values) {
    std::string bytes = "\x0a"s;
    bytes.push_back(values.size() * sizeof(float));
    bytes.append(reinterpret_cast<const char*>(values.begin()), values.size() * sizeof(float));
    return bytes;
}

static bool readSample(size_t i, uint32_t id, std::string_view bytes, Value& v,
                       const Value* bias = nullptr) {
    return sample({{}, id, 42, bytes}, i, v, bias);
}

int main() {
    // Independent byte fixture from the SSC SUID request layout, txn 0x0102.
    const auto uid = "\x0a\x12\x09"s + std::string(8, '\xab') + "\x11" + std::string(8, '\xab');
    auto expected = "\x00\x02\x01\x20\x00\x37\x00\x01\x30\x00\x2e\x00"s + uid +
                    "\x15\x00\x02\x00\x00\x1a\x04\x08\x01\x10\x00\x22\x0d\x12\x0b"
                    "\x0a\x05"
                    "accel"
                    "\x10\x00\x18\x01\x10\x01\x00\x01"s;
    assert(request(0x102, lookupId, Lookup, true, 0, "accel") == expected);
    auto stream = request(2, {1, 2}, Continuous, false, 50);
    assert(stream.find("\x1a\x04\x08\x01\x10\x01"s) != std::string::npos);
    assert(stream.find("\x0d\x00\x00\x48\x42"s) != std::string::npos);
    std::string_view name;
    Uid id;
    auto suid =
        "\x0a\x05"
        "accel"
        "\x12"s +
        uid.substr(1);
    assert(found(suid, name, id) && name == "accel" && id == lookupId);
    assert(available("\x0a\x08\x08\x03\x12\x04\x0a\x02\x28\x01"s));
    assert(!available("\x0a\x08\x08\x03\x12\x04\x0a\x02\x28\x00"s));
    const auto ev = "\x12\x12\x0d\x01\x03\x00\x00\x11\x2a\x00\x00\x00\x00\x00\x00\x00\x1a\x02\x08"s;
    auto pkt =
        "\x04\x00\x00\x22\x00\x41\x00\x02\x3e\x00\x3c\x00"s + uid + ev + "\x01"s + ev + "\x00"s;
    std::vector<Event> events;
    for (size_t n = 0; n < pkt.size(); ++n) {
        assert(decode(std::string_view(pkt).substr(0, n), events) == Result::Invalid &&
               events.empty());
    }
    for (int report : {0x21, 0x22}) {
        pkt[3] = report;
        assert(decode(pkt, events) == Result::Ok && events.size() == 2);
        assert(events[0].uid == lookupId && events[0].ticks == 42);
        Value v;
        assert(sample(events[0], Prox, v) && v.xyz[0] == 0);
        assert(sample(events[1], Prox, v) && v.xyz[0] == 5);
    }
    pkt[12] = 0xff;
    assert(decode(pkt, events) == Result::Invalid && events.empty());
    auto response = "\x02\x02\x01\x20\x00\x07\x00\x02\x04\x00\x01\x00\x03\x00"s;
    uint16_t txn = 0;
    assert(decode(response, events, &txn) == Result::Rejected && txn == 0x102);
    response[10] = 0;
    assert(decode(response, events, &txn) == Result::Ok && txn == 0x102);
    pkt[12] = 0x0a;
    assert(decode(pkt, events, &txn) == Result::Ok && txn == 0);
    Value v;
    auto xyz = "\x0a\x0c\x00\x00\x80\x3f\x00\x00\x00\xc0\x00\x00\x20\x41\x10\x03"s;
    assert(sample({{}, Measurement, 0, xyz}, Accel, v));
    assert(v.xyz[0] == 1 && v.xyz[1] == -2 && v.xyz[2] == 10 && v.accuracy == 3);
    xyz[14] = 0x20;
    assert(calibration({{}, Calibration, 0, xyz}, v) && v.accuracy == 3);
    xyz[1] = 11;
    assert(!sample({{}, Measurement, 0, xyz}, Accel, v));
    auto light = "\x0d\x00\x00\x20\x41\x0d\x00\x00\x80\x3f"s;
    assert(sample({{}, Measurement, 0, light}, Light, v) && v.xyz[0] == 10);
    assert(!sample({{}, Measurement, 0, light}, Gyro, v));
    assert(!sample({{}, Measurement, 0, "\x0d\x00\x00\x80\x7f"s}, Light, v));

    // Synthetic SI values with a nonzero runtime bias on all three axes.
    Value bias;
    auto cal = floats({1, 2, -3}) + "\x20\x02"s;
    assert(calibration({{}, 1022, 41, cal}, bias));
    const auto raw = floats({4, -5, 6}) + "\x10\x03"s;
    for (auto i : {Accel, Gyro, Mag}) {
        assert(readSample(i, 1025, raw, v, &bias));
        assert(v.xyz[0] == 3 && v.xyz[1] == -7 && v.xyz[2] == 9 && v.accuracy == 2);
    }
    for (auto i : {AccelRaw, GyroRaw, MagRaw}) {
        assert(readSample(i, 1025, raw, v, &bias));
        assert(v.xyz[0] == 4 && v.xyz[1] == -5 && v.xyz[2] == 6 && v.bias == bias.xyz);
    }
    assert(readSample(Mag, 1025, raw, v) && v.accuracy == 0 && v.xyz[0] == 4);
    assert(!readSample(MagRaw, 1022, cal, v));
    assert(!calibration({{}, 1022, 41, light}, bias));
    assert(readSample(Rear, 1025, light, v) && v.xyz[0] == 10 && v.xyz[1] == 1);
    assert(!readSample(Rear, 1025, floats({1}), v));

    const auto pair = floats({0, 0, 9.8f, 1, -2, 3}) + "\x10\x03"s;
    assert(readSample(Gravity, 1025, pair, v) && v.xyz[2] == 9.8f && v.accuracy == 3);
    assert(readSample(Linear, 1025, pair, v) && v.xyz[0] == 1 && v.xyz[1] == -2 && v.xyz[2] == 3);
    assert(!readSample(Linear, 1025, raw, v));
    assert(!readSample(Gravity, 1025, pair.substr(0, 25), v));
    for (auto i : {Rotation, Geomag, Game}) {
        assert(readSample(i, 1025, floats({0.5f, -0.5f, 0.5f, 0.5f}), v));
        assert(v.xyz[1] == -0.5f && v.w == 0.5f && v.heading == -1);
        assert(!readSample(i, 1025, raw, v));
        assert(!readSample(i, 1025, floats({0, 0, 0, 0}), v));
        assert(!readSample(i, 1025, floats({0, NAN, 0, 1}), v));
    }
    assert(readSample(Rotation, 1025, floats({0, 0, 0, 1, 0.25f}), v) && v.heading == 0.25f);
    assert(readSample(Geomag, 1025, floats({0, 0, 0, 1, 7}), v) && v.heading == -1);
    const float q = std::sqrt(0.5f);
    assert(readSample(Orientation, 1025, floats({0, 0, q, q}), v));
    assert(std::abs(v.xyz[0] - 270) < 0.01f);
    assert(readSample(Orientation, 1025, floats({q, 0, 0, q}), v));
    assert(std::abs(v.xyz[1] + 90) < 0.01f);

    for (auto i : {Device, DeviceWake}) {
        for (int n = 0; n < 4; ++n) {
            assert(readSample(i, 776, "\x08"s + char(n), v) && v.xyz[0] == n);
        }
        assert(!readSample(i, 776, "\x08\x04"s, v));
        assert(!readSample(i, 776, "\x08\x80"s, v));
        assert(!readSample(i, 769, "\x08\x01"s, v));
    }
    assert(!profiles[Device].wake && profiles[DeviceWake].wake);
    for (auto i : {Significant, Pickup, Glance}) {
        assert(profiles[i].mode == Mode::Trigger && profiles[i].wake);
        assert(!readSample(i, 129, "", v));
    }
    assert(readSample(Significant, 772, "", v) && v.xyz[0] == 1);
    assert(readSample(Pickup, 1025, floats({1, 0}), v) && v.xyz[0] == 1);
    assert(readSample(Glance, 1025, floats({2, 1}), v) && v.xyz[0] == 1);
    assert(!readSample(Glance, 1025, floats({0}), v));
    for (auto i : {Stationary, Motion}) {
        assert(!profiles[i].wake && profiles[i].mode == Mode::Trigger);
        auto config = request(1, {7, 8}, profiles[i].command);
        assert(config.find("\x15\x00\x02\x00\x00"s) != std::string::npos);
        assert(config.find("\x22\x04\x12\x02\x08"s + char(i == Motion)) != std::string::npos);
        assert(readSample(i, 768, "", v) && v.xyz[0] == 1);
        assert(!readSample(i, 772, "", v));
    }

    assert(profiles[Detector].mode == Mode::Special && profiles[Counter].mode == Mode::Change);
    assert(!readSample(Detector, 775, "\x08\x02"s, v));
    assert(readSample(Detector, 1028, "\x08\x03"s, v) && v.xyz[0] == 1);
    StepCounter counter;
    auto step = [&](uint32_t id, std::string_view bytes) {
        return counter.update({{}, id, 0, bytes}, v);
    };
    assert(!step(775, "\x08\xff\xff\xff\xff\x10"s));
    assert(step(775, "\x08\x7f"s) && v.steps == 0);
    assert(step(1028, "\x08\x81\x01"s) && v.steps == 2);
    assert(!step(1028, "\x08\x81\x01"s));
    assert(!step(1028, "\x08\x00"s));  // DSP reset
    assert(step(1028, "\x08\x01"s) && v.steps == 3);
    counter.previous.reset();  // disabled, then enabled with a new baseline
    assert(step(775, "\x08\xff\xff\xff\xff\x0f"s) && v.steps == 3);
    assert(step(1028, "\x08\x01"s) && v.steps == 5);
}
