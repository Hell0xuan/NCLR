#ifndef NCLRPerfSignpost_h
#define NCLRPerfSignpost_h

#import <Foundation/Foundation.h>
#import <os/log.h>
#import <os/signpost.h>
#import <os/proc.h>

static inline os_log_t NCLRPerfLog(void) {
    static os_log_t log;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        log = os_log_create("dev.zrxmaxlnx.nclr", OS_LOG_CATEGORY_POINTS_OF_INTEREST);
    });
    return log;
}

#define NCLR_SIGNPOST_BEGIN(name_literal)     os_signpost_id_t _nclr_sp_##name_literal = os_signpost_id_generate(NCLRPerfLog());     os_signpost_interval_begin(NCLRPerfLog(), _nclr_sp_##name_literal, #name_literal)

#define NCLR_SIGNPOST_END(name_literal)     os_signpost_interval_end(NCLRPerfLog(), _nclr_sp_##name_literal, #name_literal)

static inline void NCLRLogThermalAndMemory(const char *tag) {
    NSProcessInfoThermalState state = NSProcessInfo.processInfo.thermalState;
    size_t availMB = os_proc_available_memory() / (1024 * 1024);
    os_log_info(NCLRPerfLog(), "[%{public}s] thermal=%ld avail_mem_mb=%zu", tag, (long)state, availMB);
}

#endif
