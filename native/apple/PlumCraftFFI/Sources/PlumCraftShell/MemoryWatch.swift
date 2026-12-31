// The memory this app holds, told to the core every two seconds (`lifecycle.memory {level, used,
// total}`), which puts it on the status line and says when it runs low. Read here because only the
// platform's own calls give the number the system goes by (the footprint: compressed pages and GPU
// memory included), the one Activity Monitor shows and the one it stops an app for.

import Darwin
import Foundation
#if canImport(UIKit)
import os
#endif
import PlumCraft
import PlumCraftModels

/// One reading: what the app and the engines it started hold, what there is, and the system's word.
public struct MemoryReading: Equatable, Sendable {
    public var used: UInt64
    public var total: UInt64
    /// `normal`, `low` or `critical` (the contract's words).
    public var level: String

    public static func now() -> MemoryReading {
        #if os(macOS)
        let used = family(getpid()).reduce(UInt64(0)) { $0 + footprint($1) }
        return MemoryReading(used: used, total: ProcessInfo.processInfo.physicalMemory, level: pressure())
        #else
        // no child processes here, and the system gives each app a limit of its own
        let used = ownFootprint()
        let left = UInt64(max(os_proc_available_memory(), 0))
        let total = left == 0 ? ProcessInfo.processInfo.physicalMemory : used + left
        return MemoryReading(used: used, total: total, level: "normal")
        #endif
    }

    #if os(macOS)
    /// `root` and every process below it.
    static func family(_ root: pid_t) -> [pid_t] {
        var all = [root]
        var k = 0
        while k < all.count, all.count < 256 {
            var buffer = [pid_t](repeating: 0, count: 256)
            let n = proc_listchildpids(all[k], &buffer, Int32(buffer.count * MemoryLayout<pid_t>.size))
            for p in buffer.prefix(max(Int(n), 0)) where p > 0 && !all.contains(p) { all.append(p) }
            k += 1
        }
        return all
    }

    /// A process's footprint; 0 for one that has gone or isn't ours.
    static func footprint(_ pid: pid_t) -> UInt64 {
        var info = rusage_info_v4()
        let ok = withUnsafeMutablePointer(to: &info) { p in
            p.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V4, $0) }
        }
        return ok == 0 ? info.ri_phys_footprint : 0
    }

    /// The system's memory pressure: 1 normal, 2 warning, 4 critical.
    static func pressure() -> String {
        var level: Int32 = 1
        var size = MemoryLayout<Int32>.size
        guard sysctlbyname("kern.memorystatus_vm_pressure_level", &level, &size, nil, 0) == 0 else { return "normal" }
        return level >= 4 ? "critical" : level >= 2 ? "low" : "normal"
    }
    #else
    static func ownFootprint() -> UInt64 {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let ok = withUnsafeMutablePointer(to: &info) { p in
            p.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return ok == KERN_SUCCESS ? info.phys_footprint : 0
    }
    #endif
}

/// Reads and reports until `stop`, off the main thread: a busy window doesn't hold it up.
public final class MemoryWatch: Sendable {
    private let timer: any DispatchSourceTimer

    public init(core: PlumCore, every seconds: Double = 2) {
        let t = DispatchSource.makeTimerSource(queue: DispatchQueue(label: "plumcraft.memory", qos: .utility))
        t.schedule(deadline: .now(), repeating: seconds, leeway: .milliseconds(200))
        t.setEventHandler { [weak core] in
            let r = MemoryReading.now()
            _ = core?.post("lifecycle.memory", ["level": .string(r.level), "used": .uint(r.used), "total": .uint(r.total)])
        }
        t.resume()
        timer = t
    }

    public func stop() { timer.cancel() }
}
