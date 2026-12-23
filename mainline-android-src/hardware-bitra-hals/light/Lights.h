/*
 * SPDX-FileCopyrightText: The LineageOS Project
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <aidl/android/hardware/light/BnLights.h>

#include <cstdint>
#include <mutex>
#include <string>
#include <vector>

namespace aidl::android::hardware::light {

// Panel backlight only: bitra has no notification or button LEDs.
class Lights : public BnLights {
  public:
    ndk::ScopedAStatus setLightState(int32_t id, const HwLightState& state) override;
    ndk::ScopedAStatus getLights(std::vector<HwLight>* _aidl_return) override;
    ndk::ScopedAStatus setLightEffects(const std::vector<HwLightEffect>& effects) override;

  private:
    bool findBacklightLocked();

    std::mutex mMutex;
    std::string mBrightnessPath;
    uint32_t mMaxBrightness = 0;
};

}  // namespace aidl::android::hardware::light
