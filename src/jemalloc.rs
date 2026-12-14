use anyhow::Context;
use opentelemetry::metrics::Meter;
use tikv_jemalloc_ctl::{epoch, stats};

#[global_allocator]
static ALLOC: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[allow(non_upper_case_globals)]
#[unsafe(export_name = "malloc_conf")]
pub static malloc_conf: &[u8] = b"prof:true,prof_active:true,lg_prof_sample:19\0";

fn read(stat: impl FnOnce() -> tikv_jemalloc_ctl::Result<usize>) -> Option<u64> {
    if let Err(e) = epoch::advance() {
        tracing::warn!("Failed to advance jemalloc epoch: {e:#}");
        return None;
    }
    match stat() {
        Ok(bytes) => Some(bytes as u64),
        Err(e) => {
            tracing::warn!("Failed to read jemalloc stats: {e:#}");
            None
        }
    }
}

pub fn register_metrics(meter: &Meter) {
    macro_rules! gauge {
        ($name:literal, $description:literal, $stat:ident) => {
            meter
                .u64_observable_gauge($name)
                .with_description($description)
                .with_unit("By")
                .with_callback(|observer| {
                    if let Some(bytes) = read(stats::$stat::read) {
                        observer.observe(bytes, &[]);
                    }
                })
                .build();
        };
    }
    gauge!(
        "jemalloc_allocated_bytes",
        "Bytes allocated by the application",
        allocated
    );
    gauge!(
        "jemalloc_active_bytes",
        "Bytes in pages holding application allocations",
        active
    );
    gauge!(
        "jemalloc_resident_bytes",
        "Bytes in physically resident pages",
        resident
    );
    gauge!(
        "jemalloc_retained_bytes",
        "Bytes of virtual memory retained rather than returned to the OS",
        retained
    );
    gauge!(
        "jemalloc_mapped_bytes",
        "Bytes in active extents mapped by the allocator",
        mapped
    );
}

pub async fn dump_heap_profile() -> anyhow::Result<Vec<u8>> {
    let prof_ctl = jemalloc_pprof::PROF_CTL
        .as_ref()
        .context("jemalloc profiling is unavailable")?;
    let mut prof_ctl = prof_ctl.lock().await;
    anyhow::ensure!(prof_ctl.activated(), "jemalloc profiling is not active");
    prof_ctl.dump_pprof().context("dumping heap profile")
}
