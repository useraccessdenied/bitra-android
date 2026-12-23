// IThermal v3 over /sys/class/thermal. Thresholds come from the zone trip points.
#include <aidl/android/hardware/thermal/BnThermal.h>
#include <android-base/file.h>
#include <android-base/strings.h>
#include <android/binder_manager.h>
#include <android/binder_process.h>
#include <unistd.h>

#include <cmath>
#include <map>
#include <mutex>
#include <thread>

using namespace aidl::android::hardware::thermal;
using ndk::ScopedAStatus;

static std::string read(const std::string& path) {
    std::string s;
    if (!android::base::ReadFileToString(path, &s)) return "";
    return android::base::Trim(s);
}

static float celsius(const std::string& s) {
    return s.empty() ? NAN : strtof(s.c_str(), nullptr) / 1000.0f;
}

struct Zone {
    std::string dir, name;
    TemperatureType type;
};

static std::vector<Zone> zones() {
    std::vector<Zone> out;
    for (int i = 0; i < 128; i++) {
        std::string dir = "/sys/class/thermal/thermal_zone" + std::to_string(i) + "/";
        std::string name = read(dir + "type");
        if (name.empty()) continue;
        auto has = [&](const char* s) { return name.find(s) != std::string::npos; };
        TemperatureType type;
        if (has("cpu")) type = TemperatureType::CPU;
        else if (has("gpu")) type = TemperatureType::GPU;
        else if (has("skin") || has("xo-therm") || has("quiet")) type = TemperatureType::SKIN;
        else if (has("batt") || has("bq27")) type = TemperatureType::BATTERY;
        else continue;
        out.push_back({dir, name, type});
    }
    return out;
}

static TemperatureThreshold threshold(const Zone& z) {
    TemperatureThreshold t;
    t.type = z.type;
    t.name = z.name;
    t.hotThrottlingThresholds.assign(7, NAN);
    t.coldThrottlingThresholds.assign(7, NAN);
    for (int i = 0; i < 16; i++) {
        std::string base = z.dir + "trip_point_" + std::to_string(i);
        std::string kind = read(base + "_type");
        if (kind.empty()) break;
        ThrottlingSeverity s;
        if (kind == "passive") s = ThrottlingSeverity::SEVERE;
        else if (kind == "hot") s = ThrottlingSeverity::CRITICAL;
        else if (kind == "critical") s = ThrottlingSeverity::SHUTDOWN;
        else continue;
        float v = celsius(read(base + "_temp"));
        float& slot = t.hotThrottlingThresholds[static_cast<int>(s)];
        if (v > 0 && (std::isnan(slot) || v < slot)) slot = v;
    }
    return t;
}

static std::vector<Temperature> temperatures() {
    std::vector<Temperature> out;
    for (const auto& z : zones()) {
        Temperature t;
        t.type = z.type;
        t.name = z.name;
        t.value = celsius(read(z.dir + "temp"));
        if (std::isnan(t.value)) continue;
        t.throttlingStatus = ThrottlingSeverity::NONE;
        auto th = threshold(z).hotThrottlingThresholds;
        for (int i = 0; i < 7; i++) {
            if (t.value >= th[i]) t.throttlingStatus = static_cast<ThrottlingSeverity>(i);
        }
        out.push_back(t);
    }
    return out;
}

static ScopedAStatus illegal() { return ScopedAStatus::fromExceptionCode(EX_ILLEGAL_ARGUMENT); }

class Thermal : public BnThermal {
    using Cb = std::shared_ptr<IThermalChangedCallback>;
    using CdevCb = std::shared_ptr<ICoolingDeviceChangedCallback>;
    struct Entry {
        Cb cb;
        bool filtered;
        TemperatureType type;
    };

  public:
    Thermal() {
        std::thread([this] {
            std::map<std::string, ThrottlingSeverity> last;
            while (true) {
                sleep(5);
                for (const auto& t : temperatures()) {
                    auto it = last.emplace(t.name, ThrottlingSeverity::NONE).first;
                    if (it->second == t.throttlingStatus) continue;
                    it->second = t.throttlingStatus;
                    std::vector<Entry> entries;
                    {
                        std::lock_guard<std::mutex> l(mLock);
                        entries = mCallbacks;
                    }
                    for (const auto& e : entries) {
                        if (!e.filtered || e.type == t.type) e.cb->notifyThrottling(t);
                    }
                }
            }
        }).detach();
    }

    ScopedAStatus getCoolingDevices(std::vector<CoolingDevice>* out) override {
        out->clear();
        return ScopedAStatus::ok();
    }
    ScopedAStatus getCoolingDevicesWithType(CoolingType, std::vector<CoolingDevice>* out) override {
        out->clear();
        return ScopedAStatus::ok();
    }
    ScopedAStatus getTemperatures(std::vector<Temperature>* out) override {
        *out = temperatures();
        return ScopedAStatus::ok();
    }
    ScopedAStatus getTemperaturesWithType(TemperatureType type,
                                          std::vector<Temperature>* out) override {
        for (const auto& t : temperatures()) {
            if (t.type == type) out->push_back(t);
        }
        return ScopedAStatus::ok();
    }
    ScopedAStatus getTemperatureThresholds(std::vector<TemperatureThreshold>* out) override {
        for (const auto& z : zones()) out->push_back(threshold(z));
        return ScopedAStatus::ok();
    }
    ScopedAStatus getTemperatureThresholdsWithType(
            TemperatureType type, std::vector<TemperatureThreshold>* out) override {
        for (const auto& z : zones()) {
            if (z.type == type) out->push_back(threshold(z));
        }
        return ScopedAStatus::ok();
    }
    ScopedAStatus registerThermalChangedCallback(const Cb& cb) override {
        return add(cb, false, TemperatureType::UNKNOWN);
    }
    ScopedAStatus registerThermalChangedCallbackWithType(const Cb& cb,
                                                         TemperatureType type) override {
        return add(cb, true, type);
    }
    ScopedAStatus unregisterThermalChangedCallback(const Cb& cb) override {
        if (!cb) return illegal();
        std::lock_guard<std::mutex> l(mLock);
        auto n = std::erase_if(mCallbacks, [&](const Entry& e) {
            return e.cb->asBinder() == cb->asBinder();
        });
        return n ? ScopedAStatus::ok() : illegal();
    }
    ScopedAStatus registerCoolingDeviceChangedCallbackWithType(const CdevCb& cb,
                                                               CoolingType) override {
        return cb ? ScopedAStatus::ok() : illegal();
    }
    ScopedAStatus unregisterCoolingDeviceChangedCallback(const CdevCb& cb) override {
        return cb ? ScopedAStatus::ok() : illegal();
    }
    ScopedAStatus forecastSkinTemperature(int32_t, float*) override {
        return ScopedAStatus::fromExceptionCode(EX_UNSUPPORTED_OPERATION);
    }

  private:
    ScopedAStatus add(const Cb& cb, bool filtered, TemperatureType type) {
        if (!cb) return illegal();
        std::lock_guard<std::mutex> l(mLock);
        for (const auto& e : mCallbacks) {
            if (e.cb->asBinder() == cb->asBinder()) return illegal();
        }
        mCallbacks.push_back({cb, filtered, type});
        return ScopedAStatus::ok();
    }

    std::mutex mLock;
    std::vector<Entry> mCallbacks;
};

int main() {
    ABinderProcess_setThreadPoolMaxThreadCount(0);
    auto thermal = ndk::SharedRefBase::make<Thermal>();
    const std::string name = std::string(Thermal::descriptor) + "/default";
    if (AServiceManager_addService(thermal->asBinder().get(), name.c_str()) != STATUS_OK) return 1;
    ABinderProcess_joinThreadPool();
    return 1;
}
