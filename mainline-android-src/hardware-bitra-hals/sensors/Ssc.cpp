// SPDX-License-Identifier: Apache-2.0
#define LOG_TAG "BitraSSC"
#include "Ssc.h"

#include <fcntl.h>
#include <log/log.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>
#include <utils/SystemClock.h>

#include <algorithm>
#include <cstring>

namespace ssc {
namespace {
constexpr uint32_t service = 400;
constexpr int64_t second = 1000000000;
int openSocket() { return socket(AF_QIPCRTR, SOCK_DGRAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0); }

bool sendTo(int fd, const sockaddr_qrtr& addr, const void* payload, size_t size) {
    return TEMP_FAILURE_RETRY(sendto(fd, payload, size, MSG_DONTWAIT,
                                     reinterpret_cast<const sockaddr*>(&addr), sizeof(addr))) ==
           static_cast<ssize_t>(size);
}

int64_t monotonicNow() {
    timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec * second + ts.tv_nsec;
}

// SSC and the SM8250 architectural counter use 19.2 MHz. Sample the offset
// against CLOCK_BOOTTIME, including suspend time, without multiplying uptime.
int64_t timestamp(uint64_t ticks) {
    uint64_t counter;
    const auto before = android::elapsedRealtimeNano();
    asm volatile("isb; mrs %0, cntvct_el0" : "=r"(counter) : : "memory");
    const auto now = before + (android::elapsedRealtimeNano() - before) / 2;
    if (!ticks || ticks > counter) return now;
    uint64_t age = counter - ticks;
    if (age > uint64_t(now / 1000) * 192 / 10 || age > UINT64_MAX / 625) return now;
    return now - static_cast<int64_t>(age * 625 / 12);
}
}  // namespace

Client::Client(Deliver deliver) : deliver_(std::move(deliver)) {
    // Init owns the private tmpfs directory. Persist only the active total,
    // never the raw (possibly always-on) DSP count or a calibration record.
    stepFile_.reset(
        open("/dev/bitra-steps/count", O_RDWR | O_CREAT | O_NOFOLLOW | O_CLOEXEC, 0600));
    if (stepFile_.get() < 0) {
        ALOGW("step count will be process-local: %s", strerror(errno));
    } else {
        int64_t saved = 0;
        auto n = TEMP_FAILURE_RETRY(pread(stepFile_.get(), &saved, sizeof(saved), 0));
        if (n == sizeof(saved) && saved >= 0)
            steps_.total = saved;
        else if (n != 0)
            ALOGW("cannot restore step count");
    }
    for (const auto& p : profiles) {
        sources_.try_emplace(p.name);
        if (p.calibration) sources_.try_emplace(p.calibration);
    }
}

bool Client::start() {
    control_.reset(openSocket());
    socklen_t len = sizeof(local_);
    if (control_.get() < 0 ||
        getsockname(control_.get(), reinterpret_cast<sockaddr*>(&local_), &len) < 0)
        return false;
    local_.sq_port = QRTR_PORT_CTRL;
    qrtr_ctrl_pkt lookup{};
    lookup.cmd = QRTR_TYPE_NEW_LOOKUP;
    lookup.server.service = service;
    return sendTo(control_.get(), local_, &lookup, sizeof(lookup));
}

bool Client::send(int fd, Uid uid, Message msg, bool wake, float hz, std::string_view name) {
    if (!++txn_) ++txn_;
    auto data = request(txn_, uid, msg, wake, hz, name);
    return !data.empty() && sendTo(fd, server_, data.data(), data.size());
}

void Client::reset() {
    for (size_t i = 0; i < count; ++i) closeStream(i);
    server_ = {};
    registry_ = false;
    control_.reset();
    for (auto& entry : sources_) entry.second = {};
    discoveryTime_ = monotonicNow() + second;
}

void Client::discover(int64_t now) {
    discoveryTime_ = now + second;
    if (control_.get() < 0 && !start()) {
        ALOGE("QRTR lookup failed: %s", strerror(errno));
        reset();
        return;
    }
    if (!server_.sq_port) {
        discoveryTime_ = INT64_MAX;  // The lookup stays registered until NEW_SERVER.
        return;
    }
    if (!registry_) {
        if (!send(control_.get(), lookupId, Lookup, true, 0, "registry")) reset();
        return;
    }
    discoveryTime_ = INT64_MAX;
    // QRTR flow control is per destination port. Leave space for attribute
    // requests and service active streams between groups of lookups.
    unsigned sent = 0;
    for (auto& [name, src] : sources_) {
        if (src.ready) continue;
        if (src.retry > now) {
            discoveryTime_ = std::min(discoveryTime_, src.retry);
            continue;
        }
        if (sent == 3) {
            discoveryTime_ = std::min(discoveryTime_, now + second / 40);
            break;
        }
        ++sent;
        // Allow time for the registry to populate after boot. Back off if
        // this firmware never publishes an optional algorithm.
        src.retry = now + (++src.attempts <= 5 ? 1 : 30) * second;
        discoveryTime_ = std::min(discoveryTime_, src.retry);
        bool ok = src.uid ? send(control_.get(), src.uid, Attributes, true)
                          : send(control_.get(), lookupId, Lookup, true, 0, name);
        if (!ok) {
            reset();
            return;
        }
    }
}

void Client::discoveryEvent(const Event& ev) {
    if (ev.uid == lookupId && ev.id == Found) {
        std::string_view name;
        Uid uid;
        if (!found(ev.payload, name, uid)) return;
        if (name == "registry" && !registry_) {
            registry_ = true;
            discoveryTime_ = 0;
            ALOGI("SSC registry ready");
        }
        auto it = sources_.find(name);
        if (it != sources_.end() && !it->second.ready) {
            it->second.uid = uid;
            send(control_.get(), uid, Attributes, true);
        }
    } else if (ev.id == AttributeEvent) {
        for (auto& [name, src] : sources_) {
            if (src.uid == ev.uid && !src.ready) {
                src.ready = available(ev.payload);
                if (src.ready)
                    ALOGI("%s ready", name.data());
                else
                    src.uid = {};
            }
        }
    }
}

void Client::closeStream(size_t i) {
    auto& s = streams_[i];
    if (s.fd.get() >= 0) {
        const auto& p = profiles[i];
        send(s.fd.get(), sources_.at(p.name).uid, Disable, p.wake);
        if (s.calibration) send(s.fd.get(), sources_.at(p.calibration).uid, Disable);
    }
    if (i == Counter) steps_.previous.reset();
    s.fd.reset();
    s.period = s.watchdog = s.flushDeadline = s.retry = 0;
    s.configTxn = s.calibrationTxn = 0;
    s.calibration = s.calibrationRejected = false;
    s.biasTime = 0;
    s.bias = {};
    s.flushTxns.clear();
}

void Client::configure(size_t i, const Demand& d, int64_t now) {
    Stream& s = streams_[i];
    if (d.generation != s.generation) {
        closeStream(i);
        s = Stream{};
        s.generation = d.generation;
    }
    if (!d.enabled) return;
    const auto& p = profiles[i];
    const auto& src = sources_.at(p.name);
    if (!s.flushTxns.empty() && now >= s.flushDeadline) {
        ALOGW("%s flush timeout, reopening stream", p.name);
        closeStream(i);
        while (s.completed < d.flushes) {
            deliver_(i, 0, nullptr);
            ++s.completed;
        }
    }
    if (s.watchdog && now >= s.watchdog) {
        ALOGW("%s stalled, reopening stream", p.name);
        closeStream(i);
    }
    if (!src.ready || now < s.retry) {
        // No FIFO and no live stream to drain during discovery.
        if (s.fd.get() < 0) {
            while (s.completed < d.flushes) {
                deliver_(i, 0, nullptr);
                ++s.completed;
            }
        }
        return;
    }
    s.retry = 0;
    if (s.fd.get() < 0) s.fd.reset(openSocket());
    auto fail = [&] {
        ALOGW("cannot configure %s: %s", p.name, strerror(errno));
        closeStream(i);
        s.retry = now + second;
    };
    if (s.fd.get() < 0) return fail();
    if (p.calibration && !s.calibration && !s.calibrationRejected) {
        const auto& cal = sources_.at(p.calibration);
        if (cal.ready) {
            s.calibration = send(s.fd.get(), cal.uid, OnChange);
            if (s.calibration) s.calibrationTxn = txn_;
        }
    }
    const bool continuous = p.mode == Mode::Stream;
    if (!s.period || (continuous && s.period != d.period)) {
        if (!send(s.fd.get(), src.uid, continuous ? Continuous : p.command, p.wake,
                  continuous ? float(second) / d.period : 0))
            return fail();
        s.configTxn = txn_;
        // Zero is a valid Android period for changes, steps and triggers.
        s.period = continuous ? d.period : 1;
        // Idle triggers and an unchanged orientation can be silent indefinitely.
        s.watchdog = continuous || i == Prox || i == Light ? now + 5 * second : 0;
    }
    while (s.completed + s.flushTxns.size() < d.flushes) {
        if (!send(s.fd.get(), src.uid, Flush, p.wake)) return fail();
        if (s.flushTxns.empty()) s.flushDeadline = now + 2 * second;
        s.flushTxns.push_back(txn_);
    }
}

void Client::completeFlush(size_t i, int64_t now) {
    auto& s = streams_[i];
    // Flushed indications are ordered but carry no transaction ID. A rejected
    // request needs a local completion after all earlier requests have drained.
    do {
        s.flushTxns.pop_front();
        ++s.completed;
        deliver_(i, 0, nullptr);
    } while (!s.flushTxns.empty() && !s.flushTxns.front());
    s.flushDeadline = s.flushTxns.empty() ? 0 : now + 2 * second;
}

void Client::streamEvent(size_t i, const Event& ev, int64_t now) {
    auto& s = streams_[i];
    const auto& p = profiles[i];
    if (s.calibration && ev.uid == sources_.at(p.calibration).uid && ev.id == Calibration) {
        Value bias;
        if (ev.ticks >= s.biasTime && calibration(ev, bias)) {
            s.biasTime = ev.ticks;
            s.bias = bias;
        }
        return;
    }
    if (!(ev.uid == sources_.at(p.name).uid)) return;
    if (ev.id == Flushed) {
        if (!s.flushTxns.empty()) completeFlush(i, now);
        return;
    }
    if (ev.ticks && ev.ticks <= s.lastTicks) return;
    Value value;
    const Value* bias = s.biasTime && s.biasTime <= ev.ticks ? &s.bias : nullptr;
    if (i == Counter) {
        if (!steps_.update(ev, value)) return;
        if (stepFile_.get() >= 0 &&
            TEMP_FAILURE_RETRY(pwrite(stepFile_.get(), &value.steps, sizeof(value.steps), 0)) !=
                sizeof(value.steps)) {
            ALOGW("cannot save step count");
            stepFile_.reset();
        }
    } else if (!sample(ev, i, value, bias)) {
        return;
    }
    s.watchdog = p.mode == Mode::Stream ? now + 5 * second : 0;
    auto time = timestamp(ev.ticks);
    if (ev.ticks > s.lastTicks) time = std::max(time, s.lastTime + 1);
    if (time <= s.lastTime) return;
    s.lastTicks = ev.ticks;
    s.lastTime = time;
    deliver_(i, time, &value);
}

bool Client::receive(int fd, size_t i, int64_t now) {
    sockaddr_qrtr from{};
    socklen_t n = sizeof(from);
    ssize_t len = TEMP_FAILURE_RETRY(recvfrom(fd, buffer_.data(), buffer_.size(), MSG_DONTWAIT,
                                              reinterpret_cast<sockaddr*>(&from), &n));
    if (len < 0) return errno == EAGAIN;
    if (n != sizeof(from) || from.sq_family != AF_QIPCRTR) return true;
    if (i == count && from.sq_node == local_.sq_node && from.sq_port == QRTR_PORT_CTRL) {
        qrtr_ctrl_pkt pkt{};
        if (len != sizeof(pkt)) return true;
        memcpy(&pkt, buffer_.data(), sizeof(pkt));
        if (pkt.server.service != service || !pkt.server.port) return true;
        if (pkt.cmd == QRTR_TYPE_DEL_SERVER && server_.sq_node == pkt.server.node &&
            server_.sq_port == pkt.server.port)
            return false;
        if (pkt.cmd == QRTR_TYPE_NEW_SERVER && !server_.sq_port) {
            server_ = {AF_QIPCRTR, pkt.server.node, pkt.server.port};
            discoveryTime_ = 0;
            ALOGI("SSC at %u:%u", server_.sq_node, server_.sq_port);
        }
        return true;
    }
    if (!server_.sq_port || from.sq_node != server_.sq_node || from.sq_port != server_.sq_port)
        return true;
    uint16_t txn;
    auto result = decode({buffer_.data(), size_t(len)}, events_, &txn);
    if (txn && i < count) {
        auto& s = streams_[i];
        bool rejected = result == Result::Rejected;
        if (rejected) ALOGW("SSC rejected %s transaction %u", profiles[i].name, txn);
        if (txn == s.configTxn) {
            s.configTxn = 0;
            return !rejected;
        }
        if (txn == s.calibrationTxn) {
            s.calibrationTxn = 0;
            if (rejected) {
                s.calibration = false;
                s.calibrationRejected = true;
                s.biasTime = 0;
            }
        } else if (rejected) {
            auto it = std::find(s.flushTxns.begin(), s.flushTxns.end(), txn);
            if (it != s.flushTxns.end()) {
                *it = 0;
                if (it == s.flushTxns.begin()) completeFlush(i, now);
            }
        }
        return true;
    }
    for (const auto& ev : events_) {
        if (i == count)
            discoveryEvent(ev);
        else
            streamEvent(i, ev, now);
    }
    return true;
}

void Client::step(const std::array<Demand, count>& demand) {
    const auto now = monotonicNow();
    if (poll_[count].revents && !receive(control_.get(), count, now)) reset();
    if (now >= discoveryTime_) discover(now);
    for (size_t i = 0; i < count; ++i) {
        auto& s = streams_[i];
        if (poll_[i].revents && s.fd.get() >= 0 && demand[i].generation == s.generation &&
            !receive(s.fd.get(), i, now)) {
            closeStream(i);
            s.retry = now + second;
        }
        configure(i, demand[i], now);
    }
}

void Client::wait(int interrupt, int timeout, bool blocked) {
    auto next = discoveryTime_;
    for (size_t i = 0; i < count; ++i) {
        const auto& s = streams_[i];
        poll_[i] = {blocked ? -1 : s.fd.get(), POLLIN, 0};
        for (auto deadline : {s.watchdog, s.flushDeadline, s.retry})
            if (deadline) next = std::min(next, deadline);
    }
    if (!blocked && next != INT64_MAX) {
        auto remaining = std::max<int64_t>(0, next - monotonicNow());
        int ms = (remaining + 999999) / 1000000;
        if (timeout < 0 || ms < timeout) timeout = ms;
    }
    poll_[count] = {blocked ? -1 : control_.get(), POLLIN, 0};
    poll_[count + 1] = {interrupt, POLLIN, 0};
    if (TEMP_FAILURE_RETRY(poll(poll_.data(), poll_.size(), timeout)) < 0) {
        ALOGE("poll: %s", strerror(errno));
        usleep(100000);
    }
    if (poll_.back().revents) {
        uint64_t word;
        TEMP_FAILURE_RETRY(read(interrupt, &word, sizeof(word)));
    }
}
}  // namespace ssc
