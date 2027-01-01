// SPDX-License-Identifier: Apache-2.0
#define LOG_TAG "BitraSensors"
#include <aidl/android/hardware/sensors/BnSensors.h>
#include <android/binder_manager.h>
#include <android/binder_process.h>
#include <fmq/AidlMessageQueue.h>
#include <fmq/EventFlag.h>
#include <hardware_legacy/power.h>
#include <log/log.h>
#include <sys/eventfd.h>
#include <utils/SystemClock.h>

#include <algorithm>
#include <deque>
#include <mutex>
#include <optional>
#include <thread>

#include "Ssc.h"

using namespace aidl::android::hardware::sensors;
using aidl::android::hardware::common::fmq::MQDescriptor;
using aidl::android::hardware::common::fmq::SynchronizedReadWrite;
using android::AidlMessageQueue;
using android::hardware::EventFlag;
using ndk::ScopedAStatus;

static ScopedAStatus badValue() { return ScopedAStatus::fromExceptionCode(EX_ILLEGAL_ARGUMENT); }
static ScopedAStatus unsupported() {
    return ScopedAStatus::fromExceptionCode(EX_UNSUPPORTED_OPERATION);
}

class Sensors : public BnSensors {
    using Queue = AidlMessageQueue<Event, SynchronizedReadWrite>;

  public:
    using AckQueue = AidlMessageQueue<int32_t, SynchronizedReadWrite>;
    using Payload = Event::EventPayload;
    static constexpr char wakeName[] = "SensorsHAL_WAKEUP_bitra";

    Sensors() {
        // Preserve handles 1 and 2 from the former IIO HAL. Static for the
        // entire boot, including the interval before SSC is available.
        add(ssc::Accel, 3, SensorType::ACCELEROMETER, "ICM4x6xa Accelerometer", "TDK", 156.99f,
            0.00479f, 2500);
        add(ssc::Gyro, 4, SensorType::GYROSCOPE, "ICM4x6xa Gyroscope", "TDK", 34.9f, 34.9f / 32768,
            2500);
        add(ssc::Mag, 5, SensorType::MAGNETIC_FIELD, "MMC5603x Magnetometer", "Memsic", 3000,
            0.0976f, 10000);
        add(ssc::Light, 1, SensorType::LIGHT, "MN78911 Ambient light", "Oplus", 65535, 0.1f, 0);
        add(ssc::Prox, 2, SensorType::PROXIMITY, "MN78911 Proximity", "Oplus", 5, 5, 0);
        add(ssc::AccelRaw, 6, SensorType::ACCELEROMETER_UNCALIBRATED,
            "ICM4x6xa Accelerometer Uncalibrated", "TDK", 156.99f, 0.00479f, 2500);
        add(ssc::GyroRaw, 7, SensorType::GYROSCOPE_UNCALIBRATED, "ICM4x6xa Gyroscope Uncalibrated",
            "TDK", 34.9f, 34.9f / 32768, 2500);
        add(ssc::MagRaw, 8, SensorType::MAGNETIC_FIELD_UNCALIBRATED,
            "MMC5603x Magnetometer Uncalibrated", "Memsic", 3000, 0.0976f, 10000);
        add(ssc::Gravity, 9, SensorType::GRAVITY, "Gravity", "Qualcomm", 156.99f, 0.00479f, 5000,
            200000);
        add(ssc::Linear, 10, SensorType::LINEAR_ACCELERATION, "Linear Acceleration", "Qualcomm",
            156.99f, 0.00479f, 5000, 200000);
        add(ssc::Rotation, 11, SensorType::ROTATION_VECTOR, "Rotation Vector", "Qualcomm", 1,
            0.00001f, 5000, 200000);
        add(ssc::Game, 12, SensorType::GAME_ROTATION_VECTOR, "Game Rotation Vector", "Qualcomm", 1,
            0.00001f, 5000, 200000);
        add(ssc::Geomag, 13, SensorType::GEOMAGNETIC_ROTATION_VECTOR, "Geomagnetic Rotation Vector",
            "Qualcomm", 1, 0.00001f, 10000, 200000);
        add(ssc::Orientation, 14, SensorType::ORIENTATION, "Orientation", "Qualcomm", 360, 0.01f,
            5000, 200000);
        add(ssc::Device, 15, SensorType::DEVICE_ORIENTATION, "Device Orientation", "Oplus", 3, 1);
        add(ssc::DeviceWake, 16, SensorType::DEVICE_ORIENTATION, "Device Orientation Wake-up",
            "Oplus", 3, 1);
        add(ssc::Counter, 17, SensorType::STEP_COUNTER, "Step Counter", "Oplus", 4294967296.f, 1);
        add(ssc::Detector, 18, SensorType::STEP_DETECTOR, "Step Detector", "Oplus", 1, 1);
        add(ssc::Significant, 19, SensorType::SIGNIFICANT_MOTION, "Significant Motion", "Qualcomm",
            1, 1);
        add(ssc::Pickup, 20, SensorType::PICK_UP_GESTURE, "Pick Up Gesture", "Oplus", 1, 1);
        add(ssc::Glance, 21, SensorType::GLANCE_GESTURE, "Glance Gesture", "Oplus", 1, 1);
        add(ssc::Stationary, 22, SensorType::STATIONARY_DETECT, "Stationary Detect", "Qualcomm", 1,
            1);
        add(ssc::Motion, 23, SensorType::MOTION_DETECT, "Motion Detect", "Qualcomm", 1, 1);
        add(ssc::Rear, 24, static_cast<SensorType>(33171055), "MN29005 Rear Ambient Light",
            "Eminent", 65535, 0.1f);
        info_[ssc::Rear].typeAsString = "qti.sensor.light_rear";
        LOG_ALWAYS_FATAL_IF(interrupt_.get() < 0, "eventfd failed");
        worker_ = std::thread(&Sensors::run, this);
    }

    ~Sensors() override {
        {
            std::lock_guard guard(lock_);
            stopping_ = true;
            notify();
        }
        worker_.join();
        clearQueues();
    }

    ScopedAStatus getSensorsList(std::vector<SensorInfo>* out) override {
        out->assign(info_.begin(), info_.end());
        return ScopedAStatus::ok();
    }

    ScopedAStatus initialize(const MQDescriptor<Event, SynchronizedReadWrite>& events,
                             const MQDescriptor<int32_t, SynchronizedReadWrite>& acks,
                             const std::shared_ptr<ISensorsCallback>& callback) override {
        std::lock_guard guard(lock_);
        for (size_t i = 0; i < ssc::count; ++i) {
            reset(i, false);
            demand_[i].period = 20000000;
        }
        notify();
        clearQueues();
        if (!callback) return badValue();
        queue_ = std::make_unique<Queue>(events, true);
        acks_ = std::make_unique<AckQueue>(acks, true);
        if (!queue_->isValid() || !acks_->isValid() || !queue_->getEventFlagWord() ||
            EventFlag::createEventFlag(queue_->getEventFlagWord(), &flag_) != android::OK) {
            clearQueues();
            return badValue();
        }
        return ScopedAStatus::ok();
    }

    ScopedAStatus activate(int32_t handle, bool enabled) override {
        std::lock_guard guard(lock_);
        size_t i = find(handle);
        if (i == ssc::count) return badValue();
        if (enabled != demand_[i].enabled) {
            reset(i, enabled);
            notify();
        }
        return ScopedAStatus::ok();
    }

    ScopedAStatus batch(int32_t handle, int64_t period, int64_t latency) override {
        std::lock_guard guard(lock_);
        size_t i = find(handle);
        if (i == ssc::count || latency < 0) return badValue();
        const auto mode = ssc::profiles[i].mode;
        // VTS also passes the one-shot minDelay sentinel directly to batch().
        if (period < 0 && !(mode == ssc::Mode::Trigger && period == -1)) return badValue();
        if (mode == ssc::Mode::Trigger || mode == ssc::Mode::Special) return ScopedAStatus::ok();
        // No FIFO advertised. Deliver immediately within the latency bound.
        state_[i].next = 0;
        demand_[i].period =
            std::clamp<int64_t>(period, info_[i].minDelayUs * 1000LL, info_[i].maxDelayUs * 1000LL);
        notify();
        return ScopedAStatus::ok();
    }

    ScopedAStatus flush(int32_t handle) override {
        std::lock_guard guard(lock_);
        size_t i = find(handle);
        if (i == ssc::count || !demand_[i].enabled || ssc::profiles[i].mode == ssc::Mode::Trigger)
            return badValue();
        ++demand_[i].flushes;
        notify();
        return ScopedAStatus::ok();
    }

    ScopedAStatus setOperationMode(OperationMode mode) override {
        return mode == OperationMode::NORMAL ? ScopedAStatus::ok() : unsupported();
    }
    ScopedAStatus injectSensorData(const Event&) override { return unsupported(); }
    ScopedAStatus registerDirectChannel(const SharedMemInfo&, int32_t*) override {
        return unsupported();
    }
    ScopedAStatus unregisterDirectChannel(int32_t) override { return unsupported(); }
    ScopedAStatus configDirectReport(int32_t, int32_t, RateLevel, int32_t*) override {
        return unsupported();
    }

  private:
    void add(size_t i, int handle, SensorType type, const char* name, const char* vendor,
             float range, float resolution, int minUs = 0, int maxUs = 1000000) {
        auto& info = info_[i];
        info.sensorHandle = handle;
        info.name = name;
        info.vendor = vendor;
        info.version = 1;
        info.type = type;
        info.maxRange = range;
        info.resolution = resolution;
        info.power = 0.1f;  // provisional until measured
        info.minDelayUs = minUs;
        info.maxDelayUs = maxUs;
        switch (ssc::profiles[i].mode) {
            case ssc::Mode::Stream:
                info.flags = SensorInfo::SENSOR_FLAG_BITS_CONTINUOUS_MODE;
                break;
            case ssc::Mode::Change:
                info.flags = SensorInfo::SENSOR_FLAG_BITS_ON_CHANGE_MODE;
                break;
            case ssc::Mode::Special:
                info.flags = SensorInfo::SENSOR_FLAG_BITS_SPECIAL_REPORTING_MODE;
                info.maxDelayUs = 0;
                break;
            case ssc::Mode::Trigger:
                info.flags = SensorInfo::SENSOR_FLAG_BITS_ONE_SHOT_MODE;
                info.minDelayUs = -1;
                info.maxDelayUs = 0;
                break;
        }
        if (ssc::profiles[i].wake) info.flags |= SensorInfo::SENSOR_FLAG_BITS_WAKE_UP;
        if (i == ssc::Counter || i == ssc::Detector)
            info.requiredPermission = "android.permission.ACTIVITY_RECOGNITION";
    }

    size_t find(int32_t handle) const {
        for (size_t i = 0; i < info_.size(); ++i)
            if (info_[i].sensorHandle == handle) return i;
        return ssc::count;
    }

    struct State {
        int64_t last = 0, next = 0;
        std::optional<Event> reported;
        std::optional<Event> pending;
    };

    void reset(size_t i, bool enabled) {
        auto& d = demand_[i];
        d.enabled = enabled;
        ++d.generation;
        d.flushes = 0;
        state_[i] = {};
        std::erase_if(backlog_, [&](const Event& e) {
            return e.sensorHandle == info_[i].sensorHandle && e.sensorType != SensorType::META_DATA;
        });
    }

    void notify() {
        uint64_t one = 1;
        if (TEMP_FAILURE_RETRY(write(interrupt_.get(), &one, sizeof(one))) < 0 && errno != EAGAIN)
            ALOGE("eventfd write failed");
    }

    void release() {
        if (held_ && release_wake_lock(wakeName) == 0) held_ = false;
    }

    void clearQueues() {
        backlog_.clear();
        outstanding_ = 0;
        release();
        if (flag_) EventFlag::deleteEventFlag(&flag_);
        queue_.reset();
        acks_.reset();
    }

    void acknowledgments() {
        int32_t n;
        while (acks_ && acks_->read(&n, 1)) {
            if (n > 0) outstanding_ -= std::min(n, outstanding_);
        }
        if (android::elapsedRealtimeNano() >= deadline_) {
            outstanding_ = 0;
            release();
        } else if (!outstanding_ && backlog_.empty()) {
            release();
        }
    }

    void hold() {
        if (!held_) held_ = acquire_wake_lock(PARTIAL_WAKE_LOCK, wakeName) == 0;
        if (!held_) ALOGE("cannot acquire sensor wake lock");
        deadline_ = android::elapsedRealtimeNano() + WAKE_LOCK_TIMEOUT_SECONDS * 1000000000LL;
    }

    bool wakes(const Event& e) const {
        size_t i = find(e.sensorHandle);
        return i < ssc::count && ssc::profiles[i].wake;
    }

    bool tryWrite(const Event& e) {
        const bool wake = wakes(e);
        if (!queue_->availableToWrite()) return false;
        if (wake) {
            hold();
            ++outstanding_;
        }
        if (!queue_->write(&e, 1)) {
            if (wake) --outstanding_;
            return false;
        }
        flag_->wake(EVENT_QUEUE_FLAG_BITS_READ_AND_PROCESS);
        return true;
    }

    void post(const Event& e) {
        if (!queue_) return;
        if (backlog_.empty() && tryWrite(e)) return;
        if (wakes(e)) hold();
        backlog_.push_back(e);
    }

    void emitChange(size_t i) {
        auto& s = state_[i];
        if (!s.pending) return;
        post(*s.pending);
        s.reported = s.pending;
        s.last = s.pending->timestamp;
        s.pending.reset();
    }

    void deliver(size_t i, int64_t time, const ssc::Value* v) {
        auto& s = state_[i];
        Event e{};
        e.sensorHandle = info_[i].sensorHandle;
        if (!v) {
            emitChange(i);
            e.sensorType = SensorType::META_DATA;
            Payload::MetaData meta;
            meta.what = Payload::MetaData::MetaDataEventType::META_DATA_FLUSH_COMPLETE;
            e.payload.set<Payload::Tag::meta>(meta);
            post(e);
            return;
        }
        if (!demand_[i].enabled || time <= s.last) return;
        e.timestamp = time;
        e.sensorType = info_[i].type;
        const auto period = demand_[i].period;
        const auto mode = ssc::profiles[i].mode;
        const auto [x, y, z] = v->xyz;
        if (mode == ssc::Mode::Special || mode == ssc::Mode::Trigger) {
            e.payload.set<Payload::Tag::scalar>(1.f);
            // configure() observes this generation immediately after receive().
            // Do not reset here, which would erase an event queued behind a full FMQ.
            if (mode == ssc::Mode::Trigger) {
                demand_[i].enabled = false;
                ++demand_[i].generation;
            }
            post(e);
            s.last = time;
            return;
        }
        if (mode == ssc::Mode::Change) {
            if (i == ssc::Counter) {
                e.payload.set<Payload::Tag::stepCount>(v->steps);
            } else if (i == ssc::Rear) {
                Payload::Data channels{};
                channels.values[0] = x;
                channels.values[1] = y;
                e.payload.set<Payload::Tag::data>(channels);
            } else {
                e.payload.set<Payload::Tag::scalar>(std::clamp(x, 0.f, info_[i].maxRange));
            }
            if (s.reported && s.reported->payload == e.payload) {
                s.pending.reset();
                return;
            }
            s.pending = e;
            if (ssc::profiles[i].wake || !s.last || time >= s.last + period) emitChange(i);
            return;
        }
        // Preserve phase if the DSP rounds up to the next supported ODR.
        if (time + period / 10 < s.next) return;
        switch (i) {
            case ssc::AccelRaw:
            case ssc::GyroRaw:
            case ssc::MagRaw:
                e.payload.set<Payload::Tag::uncal>(
                    Payload::Uncal{x, y, z, v->bias[0], v->bias[1], v->bias[2]});
                break;
            case ssc::Game:
                e.payload.set<Payload::Tag::vec4>(Payload::Vec4{x, y, z, v->w});
                break;
            case ssc::Rotation:
            case ssc::Geomag: {
                Payload::Data rotation{};
                rotation.values = {x, y, z, v->w, v->heading};
                e.payload.set<Payload::Tag::data>(rotation);
                break;
            }
            default:
                e.payload.set<Payload::Tag::vec3>(
                    Payload::Vec3{x, y, z, static_cast<SensorStatus>(v->accuracy)});
                break;
        }
        post(e);
        s.last = time;
        s.next = (s.next && time < s.next + period ? s.next : time) + period;
    }

    void run() {
        ssc::Client client([this](size_t i, int64_t t, const ssc::Value* v) { deliver(i, t, v); });
        for (;;) {
            int timeout = -1;
            bool blocked;
            {
                std::lock_guard guard(lock_);
                if (stopping_) return;
                acknowledgments();
                // Drain in order before accepting another batch from SSC. Never
                // wait on the framework with the Binder mutex held.
                while (!backlog_.empty() && tryWrite(backlog_.front())) backlog_.pop_front();
                if (backlog_.empty()) client.step(demand_);
                auto now = android::elapsedRealtimeNano();
                for (size_t i = 0; i < ssc::count; ++i) {
                    auto& s = state_[i];
                    if (s.pending && now >= s.last + demand_[i].period) emitChange(i);
                    if (s.pending) timeout = 10;
                }
                blocked = !backlog_.empty();
                if (held_ || outstanding_ || blocked) timeout = 10;
            }
            client.wait(interrupt_.get(), timeout, blocked);
        }
    }

    std::array<SensorInfo, ssc::count> info_{};
    std::array<ssc::Demand, ssc::count> demand_{};
    std::array<State, ssc::count> state_{};
    std::mutex lock_;
    std::thread worker_;
    android::base::unique_fd interrupt_{eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC)};
    bool stopping_ = false;
    std::deque<Event> backlog_;
    std::unique_ptr<Queue> queue_;
    std::unique_ptr<AckQueue> acks_;
    EventFlag* flag_ = nullptr;
    int32_t outstanding_ = 0;
    int64_t deadline_ = 0;
    bool held_ = false;
};

int main() {
    ABinderProcess_setThreadPoolMaxThreadCount(0);
    auto sensors = ndk::SharedRefBase::make<Sensors>();
    const std::string name = std::string(Sensors::descriptor) + "/default";
    if (AServiceManager_addService(sensors->asBinder().get(), name.c_str()) != STATUS_OK) return 1;
    ABinderProcess_joinThreadPool();
    return 1;
}
