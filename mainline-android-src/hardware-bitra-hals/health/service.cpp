/*
 * SPDX-FileCopyrightText: The LineageOS Project
 * SPDX-License-Identifier: Apache-2.0
 */

#define LOG_TAG "health-bitra"

#include <android-base/file.h>
#include <android-base/logging.h>
#include <android-base/strings.h>
#include <android/binder_interface_utils.h>
#include <dirent.h>
#include <health-impl/ChargerUtils.h>
#include <health-impl/Health.h>
#include <health/utils.h>
#include <unistd.h>

#include <memory>
#include <string>
#include <string_view>

using aidl::android::hardware::health::BatteryChargingPolicy;
using aidl::android::hardware::health::HalHealthLoop;
using aidl::android::hardware::health::Health;
using aidl::android::hardware::health::charger::ChargerCallback;
using aidl::android::hardware::health::charger::ChargerModeMain;

namespace {

constexpr char kPowerSupplyDir[] = "/sys/class/power_supply";
constexpr std::string_view kChargerArg{"--charger"};

// The BQ28Z610 gauge may be bound by a bq27xxx driver, so match both names.
std::string findGauge() {
    std::unique_ptr<DIR, decltype(&closedir)> dir(opendir(kPowerSupplyDir), closedir);
    if (!dir) return "";
    while (dirent* entry = readdir(dir.get())) {
        const std::string name = entry->d_name;
        if (name.find("bq28z610") == std::string::npos && name.find("bq27") == std::string::npos) {
            continue;
        }
        const std::string path = std::string(kPowerSupplyDir) + "/" + name;
        std::string type;
        if (::android::base::ReadFileToString(path + "/type", &type) &&
            ::android::base::Trim(type) == "Battery") {
            return path;
        }
    }
    return "";
}

// Pin the battery attributes to the gauge. Anything left empty (no gauge found,
// or no such attribute) is discovered by BatteryMonitor.
void useGauge(healthd_config* config) {
    const std::string gauge = findGauge();
    if (gauge.empty()) {
        LOG(WARNING) << "BQ28Z610 not found, using BatteryMonitor discovery";
        return;
    }
    auto set = [&gauge](::android::String8* out, const char* attribute) {
        const std::string path = gauge + "/" + attribute;
        if (access(path.c_str(), R_OK) == 0) *out = path.c_str();
    };
    set(&config->batteryStatusPath, "status");
    set(&config->batteryHealthPath, "health");
    set(&config->batteryPresentPath, "present");
    set(&config->batteryCapacityPath, "capacity");
    set(&config->batteryCapacityLevelPath, "capacity_level");
    set(&config->batteryVoltagePath, "voltage_now");
    set(&config->batteryTemperaturePath, "temp");
    set(&config->batteryTechnologyPath, "technology");
    set(&config->batteryCurrentNowPath, "current_now");
    set(&config->batteryCurrentAvgPath, "current_avg");
    set(&config->batteryChargeCounterPath, "charge_now");
    set(&config->batteryFullChargePath, "charge_full");
    set(&config->batteryFullChargeDesignCapacityUahPath, "charge_full_design");
    set(&config->batteryCycleCountPath, "cycle_count");
}

// Read only: the project forbids writing any charger control.
class BitraHealth : public Health {
  public:
    using Health::Health;

    ndk::ScopedAStatus setChargingPolicy(BatteryChargingPolicy) override {
        return ndk::ScopedAStatus::fromExceptionCode(EX_UNSUPPORTED_OPERATION);
    }
};

}  // namespace

int main(int argc, char** argv) {
    auto config = std::make_unique<healthd_config>();
    ::android::hardware::health::InitHealthdConfig(config.get());
    useGauge(config.get());
    auto binder = ndk::SharedRefBase::make<BitraHealth>("default", std::move(config));

    if (argc >= 2 && argv[1] == kChargerArg) {
        return ChargerModeMain(binder, std::make_shared<ChargerCallback>(binder));
    }

    LOG(INFO) << "Starting health HAL.";
    auto loop = std::make_shared<HalHealthLoop>(binder, binder);
    return loop->StartLoop();
}
