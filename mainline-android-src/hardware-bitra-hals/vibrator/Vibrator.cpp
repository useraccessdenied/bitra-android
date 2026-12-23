/*
 * SPDX-FileCopyrightText: The LineageOS Project
 * SPDX-License-Identifier: Apache-2.0
 */

#define LOG_TAG "vibrator-bitra"

#include "Vibrator.h"

#include <android-base/logging.h>
#include <dirent.h>
#include <fcntl.h>
#include <linux/input.h>
#include <sys/ioctl.h>
#include <unistd.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <map>
#include <string>

namespace aidl::android::hardware::vibrator {

namespace {

constexpr char kInputDir[] = "/dev/input";
constexpr char kDeviceName[] = "aw8695-haptics";
// ff_replay::length is 16 bit and the kernel asks callers to stay below 0x7fff.
// Longer vibrations are uploaded as endless (0) and stopped by the worker.
constexpr int32_t kMaxReplayMs = 0x7fff;

constexpr size_t kLongBits = 8 * sizeof(unsigned long);
constexpr size_t kFfLongs = FF_MAX / kLongBits + 1;

struct EffectStep {
    int32_t durationMs;
    float scale;
};

// Tuned by guess for an LRA around 170 Hz, adjust on the phone.
const std::map<Effect, std::vector<EffectStep>>& effectTable() {
    static const std::map<Effect, std::vector<EffectStep>> table = {
            {Effect::TEXTURE_TICK, {{8, 0.5f}}},
            {Effect::TICK, {{10, 0.7f}}},
            {Effect::CLICK, {{15, 0.9f}}},
            {Effect::POP, {{12, 0.8f}}},
            {Effect::HEAVY_CLICK, {{25, 1.0f}}},
            {Effect::THUD, {{35, 1.0f}}},
            {Effect::DOUBLE_CLICK, {{15, 0.9f}, {90, 0.0f}, {15, 0.9f}}},
    };
    return table;
}

ndk::ScopedAStatus unsupported() {
    return ndk::ScopedAStatus::fromExceptionCode(EX_UNSUPPORTED_OPERATION);
}

ndk::ScopedAStatus deviceError() {
    return ndk::ScopedAStatus::fromExceptionCodeWithMessage(EX_ILLEGAL_STATE,
                                                            "no usable force feedback device");
}

}  // namespace

Vibrator::Vibrator() {
    {
        std::lock_guard<std::mutex> lock(mMutex);
        openDeviceLocked();  // a late driver is picked up again on first use
    }
    mWorker = std::thread(&Vibrator::workerLoop, this);
}

Vibrator::~Vibrator() {
    {
        std::lock_guard<std::mutex> lock(mMutex);
        mExit = true;
        ++mGeneration;
    }
    mCv.notify_all();
    mWorker.join();
}

bool Vibrator::openDeviceLocked() {
    if (mFd.ok()) return true;

    std::unique_ptr<DIR, decltype(&closedir)> dir(opendir(kInputDir), closedir);
    if (!dir) {
        PLOG(ERROR) << "cannot open " << kInputDir;
        return false;
    }
    while (dirent* entry = readdir(dir.get())) {
        const std::string name = entry->d_name;
        if (name.rfind("event", 0) != 0) continue;
        const std::string path = std::string(kInputDir) + "/" + name;
        ::android::base::unique_fd fd(open(path.c_str(), O_RDWR | O_CLOEXEC));
        if (!fd.ok()) continue;

        unsigned long bits[kFfLongs] = {};
        if (ioctl(fd.get(), EVIOCGBIT(EV_FF, sizeof(bits)), bits) < 0) continue;
        if (!((bits[FF_RUMBLE / kLongBits] >> (FF_RUMBLE % kLongBits)) & 1UL)) continue;

        // Same string as /sys/class/input/<event>/device/name.
        char label[80] = {};
        ioctl(fd.get(), EVIOCGNAME(sizeof(label) - 1), label);
        const bool preferred = std::string(label) == kDeviceName;
        // Keep the first other rumble device in case the expected one is absent.
        if (preferred || !mFd.ok()) {
            LOG(INFO) << "found " << path << " (" << label << ")";
            mFd = std::move(fd);
            mEffectId = -1;
        }
        if (preferred) break;
    }
    if (mFd.ok()) return true;
    LOG(ERROR) << "no input device with FF_RUMBLE";
    return false;
}

bool Vibrator::uploadLocked(uint16_t magnitude, int32_t durationMs) {
    ff_effect effect = {};
    effect.type = FF_RUMBLE;
    effect.id = mEffectId;
    effect.u.rumble.strong_magnitude = magnitude;
    effect.u.rumble.weak_magnitude = magnitude;
    effect.replay.length = durationMs <= kMaxReplayMs ? durationMs : 0;
    if (ioctl(mFd.get(), EVIOCSFF, &effect) < 0) {
        PLOG(ERROR) << "EVIOCSFF failed";
        if (errno == ENODEV) mFd.reset();
        mEffectId = -1;
        return false;
    }
    mEffectId = effect.id;
    mUploadedMs = durationMs;
    return true;
}

bool Vibrator::playLocked(bool start) {
    if (!mFd.ok() || mEffectId < 0) return false;
    input_event event = {};
    event.type = EV_FF;
    event.code = static_cast<uint16_t>(mEffectId);
    event.value = start ? 1 : 0;
    if (TEMP_FAILURE_RETRY(write(mFd.get(), &event, sizeof(event))) != sizeof(event)) {
        PLOG(ERROR) << "cannot " << (start ? "start" : "stop") << " the effect";
        if (errno == ENODEV) mFd.reset();
        return false;
    }
    mPlaying = start;
    return true;
}

bool Vibrator::submit(std::vector<Segment> segments, bool followsAmplitude,
                      const std::shared_ptr<IVibratorCallback>& callback) {
    {
        std::lock_guard<std::mutex> lock(mMutex);
        if (!openDeviceLocked()) return false;
        mSegments = std::move(segments);
        mFollowsAmplitude = followsAmplitude;
        mCallback = callback;
        ++mGeneration;
    }
    mCv.notify_all();
    return true;
}

void Vibrator::workerLoop() {
    std::unique_lock<std::mutex> lock(mMutex);
    while (!mExit) {
        mCv.wait(lock, [this] { return mExit || !mSegments.empty(); });
        if (mExit) break;

        const std::vector<Segment> segments = std::move(mSegments);
        mSegments.clear();
        std::shared_ptr<IVibratorCallback> callback = std::move(mCallback);
        mCallback = nullptr;
        const uint64_t generation = mGeneration;
        bool interrupted = false;

        for (const auto& segment : segments) {
            if (mPlaying) playLocked(false);
            const uint16_t magnitude = mFollowsAmplitude ? mAmplitude : segment.magnitude;
            if (magnitude > 0 && uploadLocked(magnitude, segment.durationMs)) playLocked(true);

            const auto deadline = std::chrono::steady_clock::now() +
                                  std::chrono::milliseconds(segment.durationMs);
            interrupted = mCv.wait_until(lock, deadline, [&] { return mGeneration != generation; });
            if (interrupted) break;
        }
        if (mPlaying) playLocked(false);

        // A request that was replaced or switched off does not report completion.
        if (!interrupted && callback != nullptr) {
            lock.unlock();
            if (auto status = callback->onComplete(); !status.isOk()) {
                LOG(WARNING) << "onComplete failed: " << status.getDescription();
            }
            callback.reset();
            lock.lock();
        }
    }
    if (mPlaying) playLocked(false);
}

ndk::ScopedAStatus Vibrator::getCapabilities(int32_t* _aidl_return) {
    *_aidl_return = IVibrator::CAP_ON_CALLBACK | IVibrator::CAP_PERFORM_CALLBACK |
                    IVibrator::CAP_AMPLITUDE_CONTROL;
    return ndk::ScopedAStatus::ok();
}

ndk::ScopedAStatus Vibrator::off() {
    {
        std::lock_guard<std::mutex> lock(mMutex);
        mSegments.clear();
        mCallback = nullptr;
        ++mGeneration;
        if (mPlaying) playLocked(false);
    }
    mCv.notify_all();
    return ndk::ScopedAStatus::ok();
}

ndk::ScopedAStatus Vibrator::on(int32_t timeoutMs,
                                const std::shared_ptr<IVibratorCallback>& callback) {
    if (timeoutMs <= 0) return ndk::ScopedAStatus::fromExceptionCode(EX_ILLEGAL_ARGUMENT);
    // The magnitude of the segment is ignored: on() always uses setAmplitude()'s value.
    if (!submit({{timeoutMs, 0xffff}}, true, callback)) return deviceError();
    return ndk::ScopedAStatus::ok();
}

ndk::ScopedAStatus Vibrator::perform(Effect effect, EffectStrength strength,
                                     const std::shared_ptr<IVibratorCallback>& callback,
                                     int32_t* _aidl_return) {
    const auto it = effectTable().find(effect);
    if (it == effectTable().end()) return unsupported();

    float strengthScale;
    switch (strength) {
        case EffectStrength::LIGHT:
            strengthScale = 0.5f;
            break;
        case EffectStrength::MEDIUM:
            strengthScale = 0.75f;
            break;
        case EffectStrength::STRONG:
            strengthScale = 1.0f;
            break;
        default:
            return unsupported();
    }

    std::vector<Segment> segments;
    int32_t totalMs = 0;
    for (const auto& step : it->second) {
        const float level = std::clamp(step.scale * strengthScale, 0.0f, 1.0f);
        segments.push_back({step.durationMs, static_cast<uint16_t>(std::lround(level * 0xffff))});
        totalMs += step.durationMs;
    }
    if (!submit(std::move(segments), false, callback)) return deviceError();
    *_aidl_return = totalMs;
    return ndk::ScopedAStatus::ok();
}

ndk::ScopedAStatus Vibrator::getSupportedEffects(std::vector<Effect>* _aidl_return) {
    _aidl_return->clear();
    for (const auto& [effect, steps] : effectTable()) _aidl_return->push_back(effect);
    return ndk::ScopedAStatus::ok();
}

ndk::ScopedAStatus Vibrator::setAmplitude(float amplitude) {
    if (!(amplitude > 0.0f && amplitude <= 1.0f)) {
        return ndk::ScopedAStatus::fromExceptionCode(EX_ILLEGAL_ARGUMENT);
    }
    std::lock_guard<std::mutex> lock(mMutex);
    mAmplitude = std::max<uint16_t>(1, std::lround(amplitude * 0xffff));
    // Re-uploading a playing effect changes its level in place.
    if (mPlaying && mFollowsAmplitude && !uploadLocked(mAmplitude, mUploadedMs)) {
        return deviceError();
    }
    return ndk::ScopedAStatus::ok();
}

ndk::ScopedAStatus Vibrator::setExternalControl(bool) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getCompositionDelayMax(int32_t*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getCompositionSizeMax(int32_t*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getSupportedPrimitives(std::vector<CompositePrimitive>*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getPrimitiveDuration(CompositePrimitive, int32_t*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::compose(const std::vector<CompositeEffect>&,
                                     const std::shared_ptr<IVibratorCallback>&) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getSupportedAlwaysOnEffects(std::vector<Effect>*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::alwaysOnEnable(int32_t, Effect, EffectStrength) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::alwaysOnDisable(int32_t) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getResonantFrequency(float*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getQFactor(float*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getFrequencyResolution(float*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getFrequencyMinimum(float*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getBandwidthAmplitudeMap(std::vector<float>*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getPwlePrimitiveDurationMax(int32_t*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getPwleCompositionSizeMax(int32_t*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getSupportedBraking(std::vector<Braking>*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::composePwle(const std::vector<PrimitivePwle>&,
                                         const std::shared_ptr<IVibratorCallback>&) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::performVendorEffect(const VendorEffect&,
                                                 const std::shared_ptr<IVibratorCallback>&) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getFrequencyToOutputAccelerationMap(
        std::vector<FrequencyAccelerationMapEntry>*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getPwleV2PrimitiveDurationMaxMillis(int32_t*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getPwleV2CompositionSizeMax(int32_t*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::getPwleV2PrimitiveDurationMinMillis(int32_t*) {
    return unsupported();
}
ndk::ScopedAStatus Vibrator::composePwleV2(const CompositePwleV2&,
                                           const std::shared_ptr<IVibratorCallback>&) {
    return unsupported();
}

}  // namespace aidl::android::hardware::vibrator
