// SPDX-License-Identifier: Apache-2.0
#pragma once

#include <android-base/unique_fd.h>
#include <linux/qrtr.h>
#include <poll.h>

#include <deque>
#include <functional>
#include <map>

#include "Protocol.h"

namespace ssc {

struct Demand {
    bool enabled = false;
    int64_t period = 20000000;
    uint64_t generation = 0;
    uint64_t flushes = 0;
};

// One worker owns the sockets. Binder only changes Demand and signals eventfd.
class Client {
  public:
    using Deliver = std::function<void(size_t, int64_t, const Value*)>;
    explicit Client(Deliver deliver);
    void step(const std::array<Demand, count>& demand);
    void wait(int interrupt, int timeout, bool blocked);

  private:
    using Fd = android::base::unique_fd;
    struct Source {
        Uid uid;
        bool ready = false;
        int64_t retry = 0;
        unsigned attempts = 0;
    };
    struct Stream {
        Fd fd;
        uint64_t generation = 0, completed = 0;
        uint16_t configTxn = 0, calibrationTxn = 0;
        std::deque<uint16_t> flushTxns;  // zero marks a rejected request
        uint64_t lastTicks = 0;
        int64_t lastTime = 0;
        int64_t period = 0, flushDeadline = 0, retry = 0, watchdog = 0;
        bool calibration = false, calibrationRejected = false;
        Value bias;
        uint64_t biasTime = 0;
    };
    bool start();
    bool send(int fd, Uid uid, Message msg, bool wake = false, float hz = 0,
              std::string_view name = {});
    void discover(int64_t now);
    void discoveryEvent(const Event& event);
    void configure(size_t i, const Demand& demand, int64_t now);
    void closeStream(size_t i);
    void completeFlush(size_t i, int64_t now);
    void streamEvent(size_t i, const Event& ev, int64_t now);
    bool receive(int fd, size_t i, int64_t now);
    void reset();

    Deliver deliver_;
    Fd control_;
    sockaddr_qrtr local_{}, server_{};
    uint16_t txn_ = 0;
    bool registry_ = false;
    int64_t discoveryTime_ = 0;
    std::map<std::string_view, Source> sources_;  // keys borrow profile literals
    StepCounter steps_;
    Fd stepFile_;
    std::array<Stream, count> streams_{};
    std::array<pollfd, count + 2> poll_{};
    std::vector<char> buffer_ = std::vector<char>(65536);
    std::vector<Event> events_;
};
}  // namespace ssc
