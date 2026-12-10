use bytemuck::Pod;
use rostl_datastructures::sharded_map::ShardedMap;
use rostl_primitives::traits::Cmov;
use std::env;
use std::hint::black_box;
use std::io;
use std::path::PathBuf;

#[path = "../ramp_latency.rs"]
mod ramp_latency;

const DEFAULT_MAX_BATCH_SIZE: u64 = 65_536;
const PRELOAD_BATCH_SIZE: usize = 65_536;

fn output_checking_enabled() -> bool {
    env::var("RAMP_CHECK_OUTPUT")
        .ok()
        .is_some_and(|v| !v.is_empty() && v != "0" && v != "false")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let n = env::args()
        .nth(1)
        .map(|value| value.parse::<usize>())
        .transpose()?
        .unwrap_or(1024);
    if n == 0 {
        return Err("map size must be greater than zero".into());
    }
    let output = env::args()
        .nth(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("ramp_latency_olabs_rostl_sharded_N{n}.csv")));

    run::<u64, _>(n, output, |k| k)
}

fn run<V, F>(
    n: usize,
    output: PathBuf,
    mut make_val: F,
) -> Result<(), Box<dyn std::error::Error>>
where
    V: Default + Ord + Cmov + Pod + std::fmt::Debug + Send + PartialEq,
    F: FnMut(u64) -> V,
{
    let mut config = ramp_latency::Config::from_env(n as u64, "olabs_rostl_sharded", output);
    config.enable_batching(DEFAULT_MAX_BATCH_SIZE);
    if config.caller_max_batch_size > u32::MAX as u64 {
        return Err(format!("RAMP_MAX_BATCH_SIZE must not exceed {}", u32::MAX).into());
    }
    let check_output = output_checking_enabled();
    config.check_output = check_output;
    if check_output {
        eprintln!("RAMP_CHECK_OUTPUT enabled: preloading {n} entries and checking every batch result");
    }

    let mut map = ShardedMap::<u64, V>::new(n);
    if check_output {
        let mut start = 0usize;
        while start < n {
            let end = (start + PRELOAD_BATCH_SIZE).min(n);
            let keys: Vec<u64> = (start as u64..end as u64).collect();
            let vals: Vec<V> = keys.iter().map(|&k| make_val(k)).collect();
            map.insert_batch_distinct(&keys, &vals);
            start = end;
        }
    } else {
        map.insert_batch_distinct(&[0], &[make_val(0)]);
    }

    let mut keys = vec![0_u64; config.caller_max_batch_size as usize];
    let n_u64 = n as u64;
    let mut lookup_batch = |first_query_id: u64, query_count: u64| -> io::Result<()> {
        let count = query_count as usize;
        if count == 0 || count > keys.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid batch query count",
            ));
        }
        let batch_keys = &mut keys[..count];
        for (offset, slot) in batch_keys.iter_mut().enumerate() {
            *slot = (first_query_id + offset as u64) % n_u64;
        }
        let results = black_box(map.get_batch(black_box(batch_keys)));
        if results.len() != count {
            return Err(io::Error::other(format!(
                "olabs_rostl_sharded batch lookup returned {} results for {} requests",
                results.len(),
                count,
            )));
        }
        if check_output {
            for (offset, (&key, got)) in batch_keys.iter().zip(results.iter()).enumerate() {
                let expected = make_val(key);
                if !got.is_some() || got.unwrap() != expected {
                    return Err(io::Error::other(format!(
                        "olabs_rostl_sharded batch lookup mismatch for query_id={}: key={}, is_some={}",
                        first_query_id + offset as u64,
                        key,
                        got.is_some(),
                    )));
                }
            }
        }
        Ok(())
    };

    let calibration_qps = ramp_latency::calibrate_batch(
        config.calibration_queries,
        config.caller_max_batch_size,
        &mut lookup_batch,
    )?;
    ramp_latency::run_batch(&config, calibration_qps, lookup_batch)?;
    Ok(())
}
