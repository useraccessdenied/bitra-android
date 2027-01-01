/*
 * SPDX-FileCopyrightText: The LineageOS Project
 * SPDX-License-Identifier: Apache-2.0
 */

#define LOG_TAG "light-bitra"

#include "Lights.h"

#include <android-base/file.h>
#include <android-base/logging.h>
#include <android-base/parseint.h>
#include <android-base/strings.h>
#include <dirent.h>

#include <algorithm>
#include <cmath>
#include <memory>

namespace aidl::android::hardware::light {

namespace {

constexpr char kBacklightDir[] = "/sys/class/backlight";
constexpr int32_t kBacklightId = 0;

// The framework puts the brightness in all three colour channels.
uint32_t colorToBrightness(int32_t color) {
    const uint32_t c = static_cast<uint32_t>(color);
    const uint32_t r = (c >> 16) & 0xff;
    const uint32_t g = (c >> 8) & 0xff;
    const uint32_t b = c & 0xff;
    return (77 * r + 150 * g + 29 * b) >> 8;
}

constexpr double kGamma = 2.2;

// Anything on stays visible; the composer uses the same floor.
constexpr uint32_t kMinOnLevel = 16;

// 0 stays off, 1..255 follows a gamma curve onto kMinOnLevel..max (max is 2047 on bitra).
uint32_t scaleBrightness(uint32_t value, uint32_t max) {
    if (value == 0) return 0;
    const double level = std::pow(value / 255.0, kGamma) * max;
    return std::clamp<uint32_t>(static_cast<uint32_t>(std::lround(level)), std::min(kMinOnLevel, max), max);
}

}  // namespace

bool Lights::findBacklightLocked() {
    if (!mBrightnessPath.empty()) return true;

    std::unique_ptr<DIR, decltype(&closedir)> dir(opendir(kBacklightDir), closedir);
    if (!dir) {
        PLOG(ERROR) << "cannot open " << kBacklightDir;
        return false;
    }
    while (dirent* entry = readdir(dir.get())) {
        if (entry->d_name[0] == '.') continue;
        const std::string base = std::string(kBacklightDir) + "/" + entry->d_name;
        std::string text;
        uint32_t max = 0;
        if (!::android::base::ReadFileToString(base + "/max_brightness", &text) ||
            !::android::base::ParseUint(::android::base::Trim(text), &max) || max == 0) {
            continue;
        }
        mBrightnessPath = base + "/brightness";
        mMaxBrightness = max;
        LOG(INFO) << "using " << mBrightnessPath << ", max " << max;
        return true;
    }
    LOG(ERROR) << "no backlight device yet";
    return false;
}

ndk::ScopedAStatus Lights::setLightState(int32_t id, const HwLightState& state) {
    if (id != kBacklightId) {
        return ndk::ScopedAStatus::fromExceptionCode(EX_UNSUPPORTED_OPERATION);
    }
    std::lock_guard<std::mutex> lock(mMutex);
    if (!findBacklightLocked()) {
        return ndk::ScopedAStatus::fromExceptionCode(EX_ILLEGAL_STATE);
    }
    const uint32_t level = scaleBrightness(colorToBrightness(state.color), mMaxBrightness);
    if (!::android::base::WriteStringToFile(std::to_string(level), mBrightnessPath)) {
        PLOG(ERROR) << "cannot write " << level << " to " << mBrightnessPath;
        return ndk::ScopedAStatus::fromExceptionCode(EX_ILLEGAL_STATE);
    }
    return ndk::ScopedAStatus::ok();
}

ndk::ScopedAStatus Lights::getLights(std::vector<HwLight>* _aidl_return) {
    HwLight backlight;
    backlight.id = kBacklightId;
    backlight.ordinal = 0;
    backlight.type = LightType::BACKLIGHT;
    backlight.minUpdatePeriodMillis = 0;
    *_aidl_return = {backlight};
    return ndk::ScopedAStatus::ok();
}

ndk::ScopedAStatus Lights::setLightEffects(const std::vector<HwLightEffect>&) {
    return ndk::ScopedAStatus::fromExceptionCode(EX_UNSUPPORTED_OPERATION);
}

}  // namespace aidl::android::hardware::light
