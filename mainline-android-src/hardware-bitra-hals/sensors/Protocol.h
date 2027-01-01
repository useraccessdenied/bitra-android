// SPDX-License-Identifier: Apache-2.0
#pragma once

#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace ssc {
struct Uid {
    uint64_t low = 0, high = 0;
    bool operator==(Uid other) const { return low == other.low && high == other.high; }
    explicit operator bool() const { return low || high; }
};
constexpr Uid lookupId{0xababababababababULL, 0xababababababababULL};
enum Message : uint32_t {
    Attributes = 1,
    Flush = 2,
    Disable = 10,
    AttributeEvent = 128,
    Flushed = 129,
    Lookup = 512,
    Continuous = 513,
    OnChange = 514,
    Found = 768,
    PsmdEvent = 768,
    Proximity = 769,
    SignificantEvent = 772,
    StepConfig = 775,
    OrientationEvent = 776,
    Calibration = 1022,
    Measurement = 1025,
    StepEvent = 1028,
    // Logical commands. Both encode as service-specific message 512.
    ConfigureStationary = 0x10000,
    ConfigureMotion,
};
enum Index : size_t {
    Accel,
    Gyro,
    Mag,
    Light,
    Prox,
    AccelRaw,
    GyroRaw,
    MagRaw,
    Gravity,
    Linear,
    Rotation,
    Game,
    Geomag,
    Orientation,
    Device,
    DeviceWake,
    Counter,
    Detector,
    Significant,
    Pickup,
    Glance,
    Stationary,
    Motion,
    Rear,
    count
};

enum class Mode { Stream, Change, Special, Trigger };
struct Profile {
    Index index;
    const char* name;
    Mode mode;
    bool wake = false;
    const char* calibration = nullptr;
    Message command = OnChange;
};

// Discovery is per data type. Each Android handle has its own SSC connection,
// rate, flush sequence, delivery policy and (where applicable) bias subscription.
inline constexpr Profile profiles[] = {
    {Accel, "accel", Mode::Stream, false, "accel_cal"},
    {Gyro, "gyro", Mode::Stream, false, "gyro_cal"},
    {Mag, "mag", Mode::Stream, false, "mag_cal"},
    {Light, "ambient_light", Mode::Change},
    {Prox, "proximity", Mode::Change, true},
    {AccelRaw, "accel", Mode::Stream, false, "accel_cal"},
    {GyroRaw, "gyro", Mode::Stream, false, "gyro_cal"},
    {MagRaw, "mag", Mode::Stream, false, "mag_cal"},
    {Gravity, "gravity", Mode::Stream},
    {Linear, "gravity", Mode::Stream},
    {Rotation, "rotv", Mode::Stream},
    {Game, "game_rv", Mode::Stream},
    {Geomag, "geomag_rv", Mode::Stream},
    {Orientation, "rotv", Mode::Stream},
    {Device, "device_orient", Mode::Change},
    {DeviceWake, "device_orient", Mode::Change, true},
    {Counter, "pedometer", Mode::Change},
    {Detector, "pedometer", Mode::Special},
    {Significant, "sig_motion", Mode::Trigger, true},
    {Pickup, "pick_up_motion", Mode::Trigger, true},
    {Glance, "amd_oplus", Mode::Trigger, true},
    {Stationary, "psmd", Mode::Trigger, false, nullptr, ConfigureStationary},
    {Motion, "psmd", Mode::Trigger, false, nullptr, ConfigureMotion},
    {Rear, "ambient_light_rear", Mode::Change},
};
static_assert(sizeof(profiles) / sizeof(Profile) == count);
static_assert(
    [] {
        for (size_t i = 0; i < count; ++i)
            if (profiles[i].index != i) return false;
        return true;
    }(),
    "Profiles must follow Index order");

struct Event {
    Uid uid;
    uint32_t id = 0;
    uint64_t ticks = 0;
    std::string_view payload;  // Borrows the datagram.
};
struct Value {
    std::array<float, 3> xyz{};
    float w = 0;
    float heading = -1;
    int accuracy = 0;
    std::array<float, 3> bias{};
    int64_t steps = 0;
};

// The SSC reports a running uint32. Keep only increments while activated.
struct StepCounter {
    int64_t total = 0;
    std::optional<uint32_t> previous;
    bool update(const Event& event, Value& out);
};

std::string request(uint16_t txn, Uid uid, Message msg, bool wake = false, float hz = 0,
                    std::string_view name = {});
enum class Result { Invalid, Rejected, Ok };
Result decode(std::string_view packet, std::vector<Event>& events, uint16_t* responseTxn = nullptr);
bool found(std::string_view payload, std::string_view& name, Uid& uid);
bool available(std::string_view payload);
bool calibration(const Event& event, Value& out);
bool sample(const Event& event, size_t index, Value& out, const Value* bias = nullptr);
}  // namespace ssc
