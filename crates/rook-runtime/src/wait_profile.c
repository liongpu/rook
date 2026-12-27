/* Profiling build only. Inspect registered threads of this worker process. */
#include <dlfcn.h>
#include <mach/arm/thread_status.h>
#include <mach/mach.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

uint32_t rook_profile_current_thread(void) {
    return pthread_mach_thread_np(pthread_self());
}

static uint64_t micros(time_value_t time) {
    return (uint64_t)time.seconds * 1000000 + (uint64_t)time.microseconds;
}

uint64_t rook_profile_waiting_cpu(uint32_t thread) {
    if (thread == MACH_PORT_NULL) {
        return UINT64_MAX;
    }
    thread_basic_info_data_t info = {0};
    mach_msg_type_number_t count = THREAD_BASIC_INFO_COUNT;
    if (thread_info(thread, THREAD_BASIC_INFO, (thread_info_t)&info, &count) != KERN_SUCCESS ||
        count != THREAD_BASIC_INFO_COUNT || info.run_state != TH_STATE_WAITING) {
        return UINT64_MAX;
    }
    return micros(info.user_time) + micros(info.system_time);
}

static void label(uintptr_t address, char *out, size_t capacity) {
    Dl_info symbol = {0};
    if (address == 0 || !dladdr((const void *)address, &symbol) || !symbol.dli_fname) {
        snprintf(out, capacity, "unknown");
        return;
    }
    const char *name = strrchr(symbol.dli_fname, '/');
    name = name ? name + 1 : symbol.dli_fname;
    if (!strcmp(name, "rook-worker")) {
        /* The worker is stripped. Only native offsets within our own image
           are useful to a matching local link map. Never emit an address. */
        snprintf(out, capacity, "rook-worker+%llx",
                 (unsigned long long)(address - (uintptr_t)symbol.dli_fbase));
    } else {
        snprintf(out, capacity, "%.24s:%.36s", name,
                 symbol.dli_sname ? symbol.dli_sname : "unknown");
    }
}

int rook_profile_wait_site(uint32_t thread, uint64_t cpu,
                           char *pc, char *lr, size_t capacity) {
    if (cpu == UINT64_MAX || rook_profile_waiting_cpu(thread) != cpu) {
        return 0;
    }
    arm_thread_state64_t state = {0};
    mach_msg_type_number_t count = ARM_THREAD_STATE64_COUNT;
    if (thread_get_state(thread, ARM_THREAD_STATE64, (thread_state_t)&state, &count) != KERN_SUCCESS ||
        count != ARM_THREAD_STATE64_COUNT || rook_profile_waiting_cpu(thread) != cpu) {
        return 0;
    }
    label(arm_thread_state64_get_pc(state), pc, capacity);
    label(arm_thread_state64_get_lr(state), lr, capacity);
    return 1;
}
