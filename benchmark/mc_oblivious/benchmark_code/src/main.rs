use aligned_cmov::{
  typenum::{U1024, U32, U56, U8},
  ArrayLength,
};
use criterion::black_box;
use mc_oblivious_map::CuckooHashTableCreator;
use mc_oblivious_ram::PathORAM4096Z4Creator;
use mc_oblivious_traits::{HeapORAMStorageCreator, OMapCreator, ObliviousHashMap, OMAP_NOT_FOUND};
use mc_rand::McRng;
use test_helper::a8_8;

pub mod common;
use common::{current_time_ns, get_mem_value, run_test_forked};

type ORAMCreatorZ4 = PathORAM4096Z4Creator<McRng, HeapORAMStorageCreator>;
type CuckooCreatorZ4 = CuckooHashTableCreator<U1024, McRng, ORAMCreatorZ4>;

fn benchmark_umap<K: ArrayLength, V: ArrayLength>(n: u64) -> i32
where
  CuckooCreatorZ4: OMapCreator<K, V, McRng>,
{
  const READ_SAMPLES: u64 = 100_000;
  let mem_start = get_mem_value().unwrap_or(0);
  let start_create_ns = current_time_ns();
  let mut umap = CuckooCreatorZ4::create(n * 5 / 4, 32, McRng::default);
  assert_eq!(umap.vartime_write(&a8_8::<K>(1), &a8_8::<V>(1), 1.into()), OMAP_NOT_FOUND);
  let end_create_ns = current_time_ns();

  let start_query_ns = current_time_ns();
  for _ in 0..READ_SAMPLES {
    let key = a8_8::<K>(1);
    let mut value = a8_8::<V>(0);
    black_box(umap.read(black_box(&key), black_box(&mut value)));
  }
  let end_query_ns = current_time_ns();
  let mem_end = get_mem_value().unwrap_or(0);
  let avg_ns = (end_query_ns - start_query_ns) as f64 / READ_SAMPLES as f64;
  report_line!(
    "UnorderedMap",
    "mc_oblivious",
    "N := {} | Key_bytes := {} | Value_bytes := {} | fill := 0.8 | Initialization_zeroed_time_us := {} | Get_latency_us := {} | Get_throughput_qps := {} | Memory_kb := {}",
    n,
    K::USIZE,
    V::USIZE,
    (end_create_ns - start_create_ns) / 1_000,
    avg_ns / 1_000.0,
    (READ_SAMPLES as f64 / (end_query_ns - start_query_ns) as f64) * 1e9,
    mem_end - mem_start
  );

  0
}

fn run_sizes(types: &str, benchmark: fn(u64) -> i32) {
  for i in 10..=28 {
    let n = 1 << i;
    let name = format!("benchmark_umap<{types}>(1<<{i})");
    run_test_forked(&name, &format!("N={n}"), || benchmark(n));
  }
}

fn main() {
  // Match olabs_rostl's selector names (bits); MobileCoin takes lengths in bytes.
  run_sizes("u64,u64", benchmark_umap::<U8, U8>);
  run_sizes("u64,B448", benchmark_umap::<U8, U56>);
  run_sizes("B256,B256", benchmark_umap::<U32, U32>);
}
