// ISensors v3: ambient light and proximity from IIO, polled.
#include <aidl/android/hardware/sensors/BnSensors.h>
#include <android-base/file.h>
#include <android-base/properties.h>
#include <android/binder_manager.h>
#include <android/binder_process.h>
#include <fmq/AidlMessageQueue.h>
#include <fmq/EventFlag.h>
#include <unistd.h>
#include <utils/SystemClock.h>

#include <mutex>
#include <thread>

using namespace aidl::android::hardware::sensors;
using aidl::android::hardware::common::fmq::MQDescriptor;
using aidl::android::hardware::common::fmq::SynchronizedReadWrite;
using android::AidlMessageQueue;
using android::hardware::EventFlag;
using ndk::ScopedAStatus;

static bool readFloat(const std::string& path, float* out) {
    std::string s;
    if (path.empty() || !android::base::ReadFileToString(path, &s)) return false;
    *out = strtof(s.c_str(), nullptr);
    return true;
}

static std::string findAttr(std::initializer_list<const char*> names) {
    for (int i = 0; i < 16; i++) {
        for (const char* n : names) {
            std::string p = "/sys/bus/iio/devices/iio:device" + std::to_string(i) + "/" + n;
            if (!access(p.c_str(), R_OK)) return p;
        }
    }
    return "";
}

struct Sensor {
    SensorInfo info;
    std::string path;
    float scale = 1;
    bool enabled = false;
    bool fresh = false;
    float last = 0;
};

static ScopedAStatus badValue() {
    return ScopedAStatus::fromExceptionCode(EX_ILLEGAL_ARGUMENT);
}
static ScopedAStatus unsupported() {
    return ScopedAStatus::fromExceptionCode(EX_UNSUPPORTED_OPERATION);
}

class Sensors : public BnSensors {
    using Queue = AidlMessageQueue<Event, SynchronizedReadWrite>;

  public:
    Sensors() {
        add(SensorType::LIGHT, "Ambient light", 65535,
            findAttr({"in_illuminance_input", "in_illuminance_raw", "in_intensity_clear_raw"}),
            SensorInfo::SENSOR_FLAG_BITS_ON_CHANGE_MODE);
        add(SensorType::PROXIMITY, "Proximity", 5, findAttr({"in_proximity_raw"}),
            SensorInfo::SENSOR_FLAG_BITS_ON_CHANGE_MODE | SensorInfo::SENSOR_FLAG_BITS_WAKE_UP);
        std::thread([this] { poll(); }).detach();
    }

    ScopedAStatus getSensorsList(std::vector<SensorInfo>* out) override {
        for (const auto& s : mSensors) out->push_back(s.info);
        return ScopedAStatus::ok();
    }
    ScopedAStatus initialize(const MQDescriptor<Event, SynchronizedReadWrite>& events,
                             const MQDescriptor<int32_t, SynchronizedReadWrite>&,
                             const std::shared_ptr<ISensorsCallback>&) override {
        std::lock_guard<std::mutex> l(mLock);
        for (auto& s : mSensors) s.enabled = false;
        if (mFlag) EventFlag::deleteEventFlag(&mFlag);
        mQueue = std::make_unique<Queue>(events, true);
        if (!mQueue->isValid() ||
            EventFlag::createEventFlag(mQueue->getEventFlagWord(), &mFlag) != android::OK) {
            mQueue.reset();
            return badValue();
        }
        return ScopedAStatus::ok();
    }
    ScopedAStatus activate(int32_t handle, bool enabled) override {
        std::lock_guard<std::mutex> l(mLock);
        Sensor* s = find(handle);
        if (!s) return badValue();
        s->fresh = enabled && !s->enabled;
        s->enabled = enabled;
        return ScopedAStatus::ok();
    }
    ScopedAStatus batch(int32_t handle, int64_t, int64_t) override {
        std::lock_guard<std::mutex> l(mLock);
        return find(handle) ? ScopedAStatus::ok() : badValue();
    }
    ScopedAStatus flush(int32_t handle) override {
        std::lock_guard<std::mutex> l(mLock);
        Sensor* s = find(handle);
        if (!s || !s->enabled) return badValue();
        Event e;
        e.sensorHandle = handle;
        e.sensorType = SensorType::META_DATA;
        Event::EventPayload::MetaData meta;
        meta.what = Event::EventPayload::MetaData::MetaDataEventType::META_DATA_FLUSH_COMPLETE;
        e.payload.set<Event::EventPayload::Tag::meta>(meta);
        post(e);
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
    void add(SensorType type, const char* name, float range, const std::string& path, int flags) {
        if (path.empty()) return;
        Sensor s;
        s.path = path;
        s.info.sensorHandle = mSensors.size() + 1;
        s.info.name = name;
        s.info.vendor = "bitra";
        s.info.version = 1;
        s.info.type = type;
        s.info.typeAsString = "";
        s.info.maxRange = range;
        s.info.resolution = 1;
        s.info.power = 0.1f;
        s.info.minDelayUs = 0;
        s.info.maxDelayUs = 0;
        s.info.requiredPermission = "";
        s.info.flags = flags;
        // IIO scale applies to raw channels only.
        auto raw = path.rfind("_raw");
        if (type == SensorType::LIGHT && raw != std::string::npos) {
            readFloat(path.substr(0, raw) + "_scale", &s.scale);
        }
        mSensors.push_back(s);
    }
    Sensor* find(int32_t handle) {
        for (auto& s : mSensors) {
            if (s.info.sensorHandle == handle) return &s;
        }
        return nullptr;
    }
    void post(const Event& e) {
        if (!mQueue || !mQueue->write(&e, 1)) return;
        mFlag->wake(static_cast<uint32_t>(EVENT_QUEUE_FLAG_BITS_READ_AND_PROCESS));
    }
    void poll() {
        // Raw proximity counts above this mean "near"; needs tuning on the device.
        const int near = android::base::GetIntProperty("ro.vendor.bitra.prox_near", 100);
        while (true) {
            usleep(200 * 1000);
            std::lock_guard<std::mutex> l(mLock);
            for (auto& s : mSensors) {
                float v;
                if (!s.enabled || !readFloat(s.path, &v)) continue;
                if (s.info.type == SensorType::PROXIMITY) {
                    v = v > near ? 0 : s.info.maxRange;
                } else {
                    v *= s.scale;
                }
                if (!s.fresh && v == s.last) continue;
                s.fresh = false;
                s.last = v;
                Event e;
                e.timestamp = android::elapsedRealtimeNano();
                e.sensorHandle = s.info.sensorHandle;
                e.sensorType = s.info.type;
                e.payload.set<Event::EventPayload::Tag::scalar>(v);
                post(e);
            }
        }
    }

    std::mutex mLock;
    std::vector<Sensor> mSensors;
    std::unique_ptr<Queue> mQueue;
    EventFlag* mFlag = nullptr;
};

int main() {
    ABinderProcess_setThreadPoolMaxThreadCount(0);
    auto sensors = ndk::SharedRefBase::make<Sensors>();
    const std::string name = std::string(Sensors::descriptor) + "/default";
    if (AServiceManager_addService(sensors->asBinder().get(), name.c_str()) != STATUS_OK) return 1;
    ABinderProcess_joinThreadPool();
    return 1;
}
