// IUsb v4 over the mainline typec class. Data disable uses the UDC soft_connect node.
#include <aidl/android/hardware/usb/BnUsb.h>
#include <aidl/android/hardware/usb/IUsbCallback.h>
#include <android-base/file.h>
#include <android-base/strings.h>
#include <android/binder_manager.h>
#include <android/binder_process.h>
#include <dirent.h>
#include <unistd.h>

#include <mutex>
#include <thread>

using namespace aidl::android::hardware::usb;
using ndk::ScopedAStatus;
using android::base::ReadFileToString;
using android::base::Trim;
using android::base::WriteStringToFile;

static const std::string kPort = "port0";
static const std::string kPath = "/sys/class/typec/port0/";

static std::string read(const std::string& path) {
    std::string s;
    if (!ReadFileToString(path, &s)) return "";
    return Trim(s);
}

// "host [device]" -> "device"
static std::string selected(const std::string& s) {
    auto a = s.find('['), b = s.find(']');
    return (a == std::string::npos || b == std::string::npos) ? s : s.substr(a + 1, b - a - 1);
}

static bool softConnect(bool enable) {
    DIR* d = opendir("/sys/class/udc");
    if (!d) return false;
    bool ok = false;
    while (dirent* e = readdir(d)) {
        if (e->d_name[0] == '.') continue;
        ok |= WriteStringToFile(enable ? "connect" : "disconnect",
                                std::string("/sys/class/udc/") + e->d_name + "/soft_connect");
    }
    closedir(d);
    return ok;
}

class Usb : public BnUsb {
  public:
    Usb() {
        // Polled so that no netlink uevent permission is needed.
        std::thread([this] {
            std::string last;
            while (true) {
                sleep(2);
                std::string now = read(kPath + "data_role") + read(kPath + "power_role") +
                                  read(kPath + "power_operation_mode") +
                                  (access("/sys/class/typec/port0-partner", F_OK) ? "0" : "1");
                if (now != last) notify();
                last = now;
            }
        }).detach();
    }

    ScopedAStatus setCallback(const std::shared_ptr<IUsbCallback>& cb) override {
        std::lock_guard<std::mutex> l(mLock);
        mCallback = cb;
        return ScopedAStatus::ok();
    }
    ScopedAStatus queryPortStatus(int64_t id) override {
        notify();
        if (auto cb = callback()) cb->notifyQueryPortStatus(kPort, Status::SUCCESS, id);
        return ScopedAStatus::ok();
    }
    ScopedAStatus enableUsbData(const std::string& port, bool enable, int64_t id) override {
        bool ok = port == kPort && softConnect(enable);
        if (ok) {
            std::lock_guard<std::mutex> l(mLock);
            mDataEnabled = enable;
        }
        if (auto cb = callback()) {
            cb->notifyEnableUsbDataStatus(port, enable, ok ? Status::SUCCESS : Status::ERROR, id);
        }
        notify();
        return ScopedAStatus::ok();
    }
    ScopedAStatus enableUsbDataWhileDocked(const std::string& port, int64_t id) override {
        if (auto cb = callback()) {
            cb->notifyEnableUsbDataWhileDockedStatus(port, Status::NOT_SUPPORTED, id);
        }
        return ScopedAStatus::ok();
    }
    ScopedAStatus enableContaminantPresenceDetection(const std::string& port, bool enable,
                                                     int64_t id) override {
        if (auto cb = callback()) {
            cb->notifyContaminantEnabledStatus(port, enable, Status::NOT_SUPPORTED, id);
        }
        return ScopedAStatus::ok();
    }
    ScopedAStatus switchRole(const std::string& port, const PortRole& role, int64_t id) override {
        if (auto cb = callback()) cb->notifyRoleSwitchStatus(port, role, Status::ERROR, id);
        return ScopedAStatus::ok();
    }
    ScopedAStatus limitPowerTransfer(const std::string& port, bool limit, int64_t id) override {
        // Charger controls are never written.
        if (auto cb = callback()) {
            cb->notifyLimitPowerTransferStatus(port, limit, Status::NOT_SUPPORTED, id);
        }
        return ScopedAStatus::ok();
    }
    ScopedAStatus resetUsbPort(const std::string& port, int64_t id) override {
        if (auto cb = callback()) cb->notifyResetUsbPortStatus(port, Status::NOT_SUPPORTED, id);
        return ScopedAStatus::ok();
    }
    ScopedAStatus queryStaticPortInformation(const std::string& port, int64_t id) override {
        if (auto cb = callback()) {
            cb->notifyQueryStaticPortInformation(port, StaticPortInformation{},
                                                 Status::NOT_SUPPORTED, id);
        }
        return ScopedAStatus::ok();
    }

  private:
    std::shared_ptr<IUsbCallback> callback() {
        std::lock_guard<std::mutex> l(mLock);
        return mCallback;
    }
    void notify() {
        auto cb = callback();
        if (!cb) return;
        std::vector<PortStatus> ports;
        if (!access(kPath.c_str(), F_OK)) {
            PortStatus s;
            s.portName = kPort;
            if (!access("/sys/class/typec/port0-partner", F_OK)) {
                std::string data = selected(read(kPath + "data_role"));
                std::string power = selected(read(kPath + "power_role"));
                if (data == "host") {
                    s.currentDataRole = PortDataRole::HOST;
                    s.currentMode = PortMode::DFP;
                } else if (data == "device") {
                    s.currentDataRole = PortDataRole::DEVICE;
                    s.currentMode = PortMode::UFP;
                }
                if (power == "source") {
                    s.currentPowerRole = PortPowerRole::SOURCE;
                } else if (power == "sink") {
                    s.currentPowerRole = PortPowerRole::SINK;
                    s.powerBrickStatus = read(kPath + "power_operation_mode") == "default"
                                                 ? PowerBrickStatus::NOT_CONNECTED
                                                 : PowerBrickStatus::CONNECTED;
                }
            }
            s.supportedModes = {PortMode::DRP};
            s.supportedContaminantProtectionModes = {ContaminantProtectionMode::NONE};
            s.contaminantDetectionStatus = ContaminantDetectionStatus::NOT_SUPPORTED;
            {
                std::lock_guard<std::mutex> l(mLock);
                s.usbDataStatus = {mDataEnabled ? UsbDataStatus::ENABLED
                                                : UsbDataStatus::DISABLED_FORCE};
            }
            ports.push_back(s);
        }
        cb->notifyPortStatusChange(ports, Status::SUCCESS);
    }

    std::mutex mLock;
    std::shared_ptr<IUsbCallback> mCallback;
    bool mDataEnabled = true;
};

int main() {
    ABinderProcess_setThreadPoolMaxThreadCount(0);
    auto usb = ndk::SharedRefBase::make<Usb>();
    const std::string name = std::string(Usb::descriptor) + "/default";
    if (AServiceManager_addService(usb->asBinder().get(), name.c_str()) != STATUS_OK) return 1;
    ABinderProcess_joinThreadPool();
    return 1;
}
