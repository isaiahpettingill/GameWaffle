#include <libriscv/machine.hpp>
#include <libriscv/util/load_binary_file.hpp>
#include <array>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <filesystem>
#include <iomanip>
#include <iostream>
#include <map>
#include <stdexcept>
#include <string_view>

using Machine = riscv::Machine<riscv::RISCV64>;
using Clock = std::chrono::steady_clock;
constexpr uint64_t entry = 0x10000;
constexpr int host_syscall = 1;
constexpr int warmup = 2000, ticks = 40000;
constexpr uint64_t instruction_limit = 250'000;

struct State {
    int64_t integer;
    double real;
};
struct Controller {
    uint64_t held = 16;
    uint64_t calls = 0;
};

static void read_input(Machine& vm) {
    auto& input = *vm.get_userdata<Controller>();
    const auto [mask] = vm.sysargs<uint64_t>();
    ++input.calls;
    vm.set_result((input.held & mask) != 0);
}

static double run(const std::filesystem::path& elf, std::string_view mode, int operations, bool probe = false, bool verbose = false) {
    const auto image = load_binary_file(elf.string());
    auto header_word = [&](size_t offset) {
        uint64_t value = 0;
        for (size_t i=0; i<8; ++i) value |= uint64_t{image.at(offset+i)} << (8*i);
        return value;
    };
    // The AOT ELF has one RX segment. Its final 12 bytes are the host-call stub.
    const auto bytes = header_word(96);
    if (header_word(24) != entry || header_word(72) != 4096 || bytes < 12 || bytes > 4108 || image.size() < 4096 + bytes)
        throw std::runtime_error("Expected an experiment AOT ELF");
    const auto host_query = entry + bytes - 12;
    const bool translate = mode == "translated";
    riscv::MachineOptions<riscv::RISCV64> options;
    options.memory_max = 4u << 20;
    options.stack_size = 64u << 10;
    options.translate_enabled = translate;
    options.translate_use_register_caching = true;
#ifdef RISCV_ASMJIT
    options.asmjit_enabled = mode == "asmjit";
    options.asmjit_override_bintr = options.asmjit_enabled;
#endif
    options.translation_cache = std::getenv("GW_RISCV_CACHE") != nullptr;
    options.verbose_loader = verbose || std::getenv("GW_RISCV_VERBOSE") != nullptr;
    options.translate_timing = options.verbose_loader;
    options.translator_jump_hints = { host_query };
    const auto startup = Clock::now();
    if (options.verbose_loader) std::cerr << "Creating machine: " << elf.stem().string() << ' ' << mode << '\n';
    Machine vm{image, options};
    if (options.verbose_loader) std::cerr << "Machine created\n";
    Controller controller;
    vm.set_userdata(&controller);
    const auto state = vm.memory.mmap_allocate(4096);
    const State initial{};
    vm.memory.memcpy(state, &initial, sizeof initial);
    auto call = [&] { vm.vmcall<instruction_limit>(entry, state, host_query); };
    if (options.verbose_loader) std::cerr << "Calling tick\n";
    call();
    if (options.verbose_loader) std::cerr << "First tick returned\n";
    const auto& segment = vm.memory.exec_segment_for(entry);
    if (translate && !segment->is_binary_translated()) {
        throw std::runtime_error("libriscv did not install a translated execute segment");
    }
    if (mode == "asmjit" && !segment->is_asmjit_translated()) {
        throw std::runtime_error("libriscv did not install an asmjit execute segment");
    }
    const double startup_ms = std::chrono::duration<double, std::milli>(Clock::now() - startup).count();
    for (int i=1; i<warmup; ++i) call();
    std::array<double, 5> samples{};
    for (auto& sample : samples) {
        const auto start = Clock::now();
        for (int i=0; i<ticks; ++i) {
            controller.held = (i & 1) == 0 ? 16 : 0;
            call();
        }
        sample = std::chrono::duration<double,std::nano>(Clock::now() - start).count() / ticks;
    }
    State result{};
    vm.memory.memcpy_out(&result, state, sizeof result);
    const auto name = elf.stem().string();
    if (probe) {
        if (result.integer != 0 || result.real != 0. || controller.calls != uint64_t(operations) * (warmup + ticks * 5))
            throw std::runtime_error("Host-call probe did not execute the expected number of calls");
    } else if (name == "real") {
        if (!(result.real > .999 && result.real <= 1.001 && controller.calls == 0))
            throw std::runtime_error("Real workload diverged");
    } else {
        const auto expected = 7LL * operations * (warmup + ticks * 5 / (name == "host" ? 2 : 1));
        if (result.integer != expected || controller.calls != (name == "host" ? operations * (warmup + ticks * 5) : 0u))
            throw std::runtime_error("Integer or host workload diverged");
    }
    std::sort(samples.begin(), samples.end());
    std::cout << name << ' ' << mode << ' ' << std::fixed << std::setprecision(1)
        << samples[2] / (probe ? 1 : operations) << (probe ? " ns/tick · " : " ns/iteration · ")
        << startup_ms << " ms startup\n";
    return samples[2];
}

int main(int argc, char** argv) try {
    if (argc < 2 || argc > 4) throw std::runtime_error("Usage: bench-riscv FIXTURE_DIRECTORY [MODE] [FIXTURE]");
    Machine::install_syscall_handler(host_syscall, read_input);
    const std::filesystem::path fixtures(argv[1]);
    for (const auto mode : {"threaded", "translated",
#ifdef RISCV_ASMJIT
        "asmjit",
#endif
    }) {
        if (argc >= 3 && std::string_view(mode) != argv[2]) continue;
        for (const auto& [name, operations] : std::map<std::string, int>{{"integer",64},{"real",10},{"host",64}}) {
            if (argc < 4 || name == argv[3]) run(fixtures / (name + ".elf"), mode, operations, false, argc == 4);
        }
        if (argc == 4) continue;
        const auto empty = run(fixtures / "call0.elf", mode, 0, true);
        const auto single = run(fixtures / "call1.elf", mode, 1, true);
        const auto batch = run(fixtures / "call64.elf", mode, 64, true);
        std::cout << mode << " host call: " << single-empty << " ns single delta; "
            << (batch-single)/63. << " ns/call batch slope (includes guest call and return)\n";
    }
    return 0;
} catch (const std::exception& error) {
    std::cerr << error.what() << '\n';
    return 1;
}
