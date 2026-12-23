// Minimal IPower v7: only INTERACTIVE is accepted (and needs no action).
#include <aidl/android/hardware/power/BnPower.h>
#include <android/binder_manager.h>
#include <android/binder_process.h>

using namespace aidl::android::hardware::power;
using ndk::ScopedAStatus;

static ScopedAStatus ok() { return ScopedAStatus::ok(); }
static ScopedAStatus unsupported() {
    return ScopedAStatus::fromExceptionCode(EX_UNSUPPORTED_OPERATION);
}

class Power : public BnPower {
  public:
    ScopedAStatus setMode(Mode, bool) override { return ok(); }
    ScopedAStatus isModeSupported(Mode type, bool* out) override {
        *out = type == Mode::INTERACTIVE;
        return ok();
    }
    ScopedAStatus setBoost(Boost, int32_t) override { return ok(); }
    ScopedAStatus isBoostSupported(Boost, bool* out) override {
        *out = false;
        return ok();
    }
    ScopedAStatus createHintSession(int32_t, int32_t, const std::vector<int32_t>&, int64_t,
                                    std::shared_ptr<IPowerHintSession>*) override {
        return unsupported();
    }
    ScopedAStatus createHintSessionWithConfig(int32_t, int32_t, const std::vector<int32_t>&,
                                              int64_t, SessionTag, SessionConfig*,
                                              std::shared_ptr<IPowerHintSession>*) override {
        return unsupported();
    }
    ScopedAStatus getHintSessionPreferredRate(int64_t*) override { return unsupported(); }
    ScopedAStatus getSessionChannel(int32_t, int32_t, ChannelConfig*) override {
        return unsupported();
    }
    ScopedAStatus closeSessionChannel(int32_t, int32_t) override { return unsupported(); }
    ScopedAStatus getSupportInfo(SupportInfo* out) override {
        *out = SupportInfo{};
        out->modes = 1LL << static_cast<int>(Mode::INTERACTIVE);
        return ok();
    }
    ScopedAStatus getCpuHeadroom(const CpuHeadroomParams&, CpuHeadroomResult*) override {
        return unsupported();
    }
    ScopedAStatus getGpuHeadroom(const GpuHeadroomParams&, GpuHeadroomResult*) override {
        return unsupported();
    }
    ScopedAStatus sendCompositionData(const std::vector<CompositionData>&) override {
        return unsupported();
    }
    ScopedAStatus sendCompositionUpdate(const CompositionUpdate&) override {
        return unsupported();
    }
};

int main() {
    ABinderProcess_setThreadPoolMaxThreadCount(0);
    auto power = ndk::SharedRefBase::make<Power>();
    const std::string name = std::string(Power::descriptor) + "/default";
    if (AServiceManager_addService(power->asBinder().get(), name.c_str()) != STATUS_OK) return 1;
    ABinderProcess_joinThreadPool();
    return 1;
}
