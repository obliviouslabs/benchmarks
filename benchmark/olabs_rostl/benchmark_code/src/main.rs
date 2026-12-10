use rand::Rng;
use rostl_oram::{
  circuit_oram::CircuitORAM, prelude::PositionType
};
use rostl_datastructures::array::DynamicArray;
use rostl_datastructures::map::UnsortedMap;
pub mod common;
use common::{current_time_ns, get_mem_value, run_test_forked};
use std::hint::black_box;
use ahash::RandomState;
use bytemuck::{Zeroable, Pod};
use rostl_datastructures::map::OHash;
use rostl_datastructures::sharded_map::ShardedMap;
use rostl_primitives::{
  cmov_body, cxchg_body, impl_cmov_for_generic_pod, impl_cmov_for_pod,
  ooption::OOption,
  sharded_utils::WorkerPool,
  traits::{Cmov, _Cmovbase},
};
use rostl_sort::{
  bitonic::{bitonic_payload_sort_par, bitonic_sort_par},
  compaction::{compact_payload_par, distribute_payload_par},
};



fn benchmark_nroram<VT: Default + Cmov + Pod + std::fmt::Debug>(n: usize) -> i32 {
  const READ_SAMPLES :u64 = 1_000_000;
  let mem_start = get_mem_value().unwrap_or(0);
  let start_create_ns = current_time_ns();
  let mut rng = rand::rng();

  let mut nroram = CircuitORAM::<VT>::new(n);
  nroram.write_or_insert(0, 0, 0, VT::default());
  let end_create_ns = current_time_ns();

  let start_query_ns = current_time_ns();
  for _ in 0..READ_SAMPLES {
    let pos = rng.random_range(0..n as PositionType);
    let mut _value = VT::default();
    black_box(nroram.read(pos, black_box(0), black_box(0), &mut _value));
  }
  let end_query_ns = current_time_ns();
  let mem_end = get_mem_value().unwrap_or(0);

  let mem_diff = mem_end - mem_start;
  let create_time_ns = end_create_ns - start_create_ns;
  let avg_ns = (end_query_ns - start_query_ns) as f64 / READ_SAMPLES as f64;

  report_line!(
    "NRORAM",
    "olabs_rostl",
    "N := {} | Key_bytes := 8 | Value_bytes := {} | Initialization_zeroed_time_us := {} | Read_latency_us := {} | Read_throughput_qps := {} | Memory_kb := {}",
    n,
    size_of::<VT>(),
    create_time_ns / 1_000,
    avg_ns / 1_000.0,
    (READ_SAMPLES as f64 / (end_query_ns - start_query_ns) as f64) * 1e9,
    mem_diff
  );

  0
}

fn benchmark_roram<VT: Default + Cmov + Pod + std::fmt::Debug>(n: usize) -> i32 {
  const READ_SAMPLES :u64 = 500_000;
  let mem_start = get_mem_value().unwrap_or(0);
  let start_create_ns = current_time_ns();
  let mut rng = rand::rng();

  let mut roram = DynamicArray::<VT>::new(n);
  roram.write(0, VT::default());
  let end_create_ns = current_time_ns();

  let start_query_ns = current_time_ns();
  for _ in 0..READ_SAMPLES {
    let pos = rng.random_range(0..n);
    let mut _value = VT::default();
    black_box(roram.read(black_box(pos), &mut _value));
  }
  let end_query_ns = current_time_ns();
  let mem_end = get_mem_value().unwrap_or(0);

  let mem_diff = mem_end - mem_start;
  let create_time_ns = end_create_ns - start_create_ns;
  let avg_ns = (end_query_ns - start_query_ns) as f64 / READ_SAMPLES as f64;

  report_line!(
    "RORAM",
    "olabs_rostl",
    "N := {} | Key_bytes := 8 | Value_bytes := {} | Initialization_zeroed_time_us := {} | Read_latency_us := {} | Read_throughput_qps := {} | Memory_kb := {}",
    n,
    size_of::<VT>(),
    create_time_ns / 1_000,
    avg_ns / 1_000.0,
    (READ_SAMPLES as f64 / (end_query_ns - start_query_ns) as f64) * 1e9,
    mem_diff
  );

  0
}

trait FromIndex: Copy {
  fn from_index(i: usize) -> Self;
}

impl FromIndex for u64 {
  #[inline]
  fn from_index(i: usize) -> Self {
    i as u64
  }
}

#[repr(C)]
#[derive(Default, Clone, Copy, Debug, Zeroable, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct B256([u64; 4]);
unsafe impl Pod for B256 {}
impl_cmov_for_pod!(B256);

impl FromIndex for B256 {
  #[inline]
  fn from_index(i: usize) -> Self {
    Self([i as u64, 0, 0, 0])
  }
}

#[derive(Default, Clone, Copy, Debug, Zeroable, PartialEq, Eq, PartialOrd, Ord)]
struct B448 {
  a: u64,
  b: u64,
  c: u64,
  d: u64,
  e: u64,
  f: u64,
  g: u64,
}
unsafe impl Pod for B448 {}
impl_cmov_for_pod!(B448);



fn benchmark_umap<KT, VT>(n: usize) -> i32
where
  KT: OHash + Default + Ord + Cmov + Pod + std::fmt::Debug + Send,
  VT: Default + Ord + Cmov + Pod + std::fmt::Debug + Send,
{
  let mem_start = get_mem_value().unwrap_or(0);
  let start_create_ns = current_time_ns();
  const READ_SAMPLES :u64 = 500_000;

  let mut umap = UnsortedMap::<KT, VT>::new(n);
  umap.insert(KT::default(), VT::default());
  let end_create_ns = current_time_ns();

  let start_query_ns = current_time_ns();
  for _ in 0..READ_SAMPLES {
    let mut _value = VT::default();
    black_box(umap.get(black_box(KT::default()), black_box(&mut _value)));
  }
  let end_query_ns = current_time_ns();
  let mem_end = get_mem_value().unwrap_or(0);
  let mem_diff = mem_end - mem_start;
  let create_time_ns = end_create_ns - start_create_ns;
  let avg_ns = (end_query_ns - start_query_ns) as f64 / READ_SAMPLES as f64;
  report_line!(
    "UnorderedMap",
    "olabs_rostl",
    "N := {} | Key_bytes := {} | Value_bytes := {} | fill := 0.8 | Initialization_zeroed_time_us := {} | Get_latency_us := {} | Get_throughput_qps := {} | Memory_kb := {}",
    n,
    size_of::<KT>(),
    size_of::<VT>(),
    create_time_ns / 1_000,
    avg_ns / 1_000.0,
    (READ_SAMPLES as f64 / (end_query_ns - start_query_ns) as f64) * 1e9,
    mem_diff
  );

  0
}


fn benchmark_sharded_umap<KT, VT, const QUERIES_PER_BATCH: usize>(n: usize) -> i32
where
  KT: OHash + Default + Ord + Cmov + Pod + std::fmt::Debug + Send + FromIndex,
  VT: Default + Ord + Cmov + Pod + std::fmt::Debug + Send,
{
  const READ_SAMPLES :usize = 1_000_000;
  // const READ_SAMPLES :usize = 100_000;

  let mem_start = get_mem_value().unwrap_or(0);
  let start_create_ns = current_time_ns();

  let num_batches = READ_SAMPLES.div_ceil(QUERIES_PER_BATCH) as usize;
  let num_queries = num_batches * QUERIES_PER_BATCH;

  let mut umap = ShardedMap::<KT, VT>::new(n);
  let end_create_ns = current_time_ns();

  let mut keys = vec![KT::default(); QUERIES_PER_BATCH];
  // let mut rng = rand::rng();
  for i in 0..QUERIES_PER_BATCH {
    keys[i] = KT::from_index(i);
  }

  let start_query_ns = current_time_ns();
  for _ in 0..num_batches {
    let _vals = black_box(umap.get_batch(black_box(&keys)));
  }

  let end_query_ns = current_time_ns();
  let mem_end = get_mem_value().unwrap_or(0);
  let mem_diff = mem_end - mem_start;
  let create_time_ns = end_create_ns - start_create_ns;
  let avg_latency_ns = (end_query_ns - start_query_ns) as f64 / num_batches as f64;
  let throughput_qps = (num_queries as f64 / (end_query_ns - start_query_ns) as f64) * 1e9;

  report_line!(
    "UnorderedMap",
    "olabs_rostl_sharded",
    "N := {} | Key_bytes := {} | Value_bytes := {} | fill := 0.8 | Batch_size := {} | Shards := 15 | Initialization_zeroed_time_us := {} | Get_latency_us := {} | Get_throughput_qps := {} | Memory_kb := {}",
    n,
    size_of::<KT>(),
    size_of::<VT>(),
    QUERIES_PER_BATCH,
    create_time_ns / 1_000,
    avg_latency_ns / 1_000.0,
    throughput_qps,
    mem_diff
  );

  0
}

const LB_SHARDS: usize = 15;

#[repr(C, align(8))]
#[derive(Debug, Default, Clone, Copy, Zeroable, PartialEq, Eq)]
struct LbKeyWithPart<K> {
  key: K,
  partition: u32,
  order: u32,
}
unsafe impl<K: Pod> Pod for LbKeyWithPart<K> {}
impl_cmov_for_generic_pod!(LbKeyWithPart<K>; where K: Pod);

impl<K: Pod + Ord> LbKeyWithPart<K> {
  #[inline]
  fn cmp_ct(&self, other: &Self) -> std::cmp::Ordering {
    let part = self.partition.cmp(&other.partition) as i8;
    let key = self.key.cmp(&other.key) as i8;
    let ord = self.order.cmp(&other.order) as i8;

    let mut res = ord;
    res.cmov(&key, key != 0);
    res.cmov(&part, part != 0);
    res.cmp(&0)
  }
}

impl<K: Pod + Ord> PartialOrd for LbKeyWithPart<K> {
  #[inline]
  fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
    Some(self.cmp(other))
  }
}

impl<K: Pod + Ord> Ord for LbKeyWithPart<K> {
  #[inline]
  fn cmp(&self, other: &Self) -> std::cmp::Ordering {
    self.cmp_ct(other)
  }
}

#[derive(Default)]
struct LbScratch<K, V: Cmov + Pod> {
  keyinfo: Vec<LbKeyWithPart<K>>,
  res: Vec<OOption<V>>,
  order: Vec<u32>,
  prefix_sum_1: Vec<usize>,
  prefix_sum_2: Vec<usize>,
}

const fn compute_safe_batch_size(n: usize) -> usize {
  if n == 0 {
    return 0;
  }
  let min_b = n.div_ceil(LB_SHARDS);
  const L: u128 = 31;
  let pl = (LB_SHARDS as u128) * L;
  let rad = pl * pl + 18 * L * (n as u128) * ((LB_SHARDS - 1) as u128);
  let isq = rad.isqrt();
  let ceil_sqrt = if isq * isq < rad { isq + 1 } else { isq };
  let b_bern = (3 * (n as u128) + pl + ceil_sqrt).div_ceil(3 * (LB_SHARDS as u128)) as usize;

  let mut b_small = n;
  if n <= 128 {
    let mut comb: u128 = 1;
    let mut p_pow: u128 = 1;
    let mut k = 1usize;
    while k <= n {
      let Some(prod) = comb.checked_mul((n - k + 1) as u128) else {
        break;
      };
      comb = prod / (k as u128);
      if comb <= (p_pow >> 40) {
        b_small = k - 1;
        break;
      }
      let Some(next_p) = p_pow.checked_mul(LB_SHARDS as u128) else {
        break;
      };
      p_pow = next_p;
      k += 1;
    }
  }

  let best = if b_small < b_bern { b_small } else { b_bern };
  let capped = if best < n { best } else { n };
  if capped > min_b {
    capped
  } else {
    min_b
  }
}

struct LoadBalancingBenchmark<K, V>
where
  K: OHash + Pod + Default + std::fmt::Debug + Send + Ord,
  V: Cmov + Pod + Default + std::fmt::Debug + Send,
{
  random_state: RandomState,
  pool: WorkerPool<(), LB_SHARDS>,
  scratch: LbScratch<K, V>,
}

impl<K, V> LoadBalancingBenchmark<K, V>
where
  K: OHash + Pod + Default + std::fmt::Debug + Send + Ord,
  V: Cmov + Pod + Default + std::fmt::Debug + Send,
{
  fn new() -> Self {
    Self {
      random_state: RandomState::new(),
      pool: WorkerPool::new(|_| ()),
      scratch: LbScratch::default(),
    }
  }

  #[inline(always)]
  fn get_partition(&self, key: &K) -> u32 {
    (self.random_state.hash_one(key) % LB_SHARDS as u64) as u32
  }

  /// Runs the exact `ShardedMap::get_batch` load-balancing and reverse-routing pipeline,
  /// omitting only the per-shard map lookup step (matching C++ `LoadBalancingBenchmark`).
  fn balance_batch(&mut self, keys: &[K]) -> Vec<OOption<V>> {
    let n = keys.len();
    assert!(n > 0 && n <= u32::MAX as usize);
    let b = compute_safe_batch_size(n);
    let bp = b * LB_SHARDS;

    self.scratch.keyinfo.resize(bp, LbKeyWithPart::zeroed());
    for (i, &k) in keys.iter().enumerate() {
      let partition = self.get_partition(&k);
      let slot = &mut self.scratch.keyinfo[i];
      slot.key = k;
      slot.partition = partition;
      slot.order = i as u32;
    }
    for slot in &mut self.scratch.keyinfo[n..bp] {
      slot.key = K::zeroed();
      slot.partition = LB_SHARDS as u32;
      slot.order = u32::MAX;
    }

    bitonic_sort_par(&mut self.scratch.keyinfo[..n], &mut self.pool);
    self.scratch.order.resize(n, 0);
    for (dst, src) in self.scratch.order.iter_mut().zip(&self.scratch.keyinfo[..n]) {
      *dst = src.order;
    }

    let mut par_load = [0usize; LB_SHARDS];
    self.scratch.prefix_sum_1.resize(n + 1, 0);
    self.scratch.prefix_sum_1[0] = 0;
    self.scratch.prefix_sum_1[1] = 1;
    for (j, load) in par_load.iter_mut().enumerate() {
      load.cmov(&1, self.scratch.keyinfo[0].partition == j as u32);
    }
    for i in 1..n {
      let new_key = self.scratch.keyinfo[i].key != self.scratch.keyinfo[i - 1].key;
      let prev = self.scratch.prefix_sum_1[i];
      let mut ps = prev;
      let alt = prev + 1;
      ps.cmov(&alt, new_key);
      self.scratch.prefix_sum_1[i + 1] = ps;

      let part = self.scratch.keyinfo[i].partition;
      for (j, load) in par_load.iter_mut().enumerate() {
        let cond = (part == j as u32) & new_key;
        let alt_load = *load + 1;
        load.cmov(&alt_load, cond);
      }
    }

    compact_payload_par(
      &mut self.scratch.keyinfo[..n],
      &self.scratch.prefix_sum_1,
      &mut self.pool,
    );

    for (j, &load) in par_load.iter().enumerate() {
      assert!(load <= b, "Too many distinct keys in partition {j}: {load}, exceeds b={b}");
    }

    let mut par_load_ps = [0usize; LB_SHARDS + 1];
    for j in 0..LB_SHARDS {
      par_load_ps[j + 1] = par_load_ps[j] + par_load[j];
    }
    self.scratch.prefix_sum_2.resize(bp + 1, 0);
    self.scratch.prefix_sum_2[0] = 0;
    for (j, (&load, &base)) in par_load.iter().zip(&par_load_ps[..LB_SHARDS]).enumerate() {
      for i in 0..b {
        let mut rank_in_part = i + 1;
        rank_in_part.cmov(&load, rank_in_part > load);
        self.scratch.prefix_sum_2[j * b + i + 1] = base + rank_in_part;
      }
    }

    distribute_payload_par(&mut self.scratch.keyinfo, &self.scratch.prefix_sum_2, &mut self.pool);

    // Per-shard map queries are intentionally omitted here so only load balancing is timed.
    self.scratch.res.resize(self.scratch.keyinfo.len(), OOption::default());

    compact_payload_par(&mut self.scratch.res, &self.scratch.prefix_sum_2, &mut self.pool);
    distribute_payload_par(
      &mut self.scratch.res[..n],
      &self.scratch.prefix_sum_1,
      &mut self.pool,
    );
    for i in 1..n {
      let is_dup = self.scratch.prefix_sum_1[i + 1] == self.scratch.prefix_sum_1[i];
      let prev = self.scratch.res[i - 1];
      self.scratch.res[i].cmov(&prev, is_dup);
    }

    bitonic_payload_sort_par(&mut self.scratch.order, &mut self.scratch.res[..n], &mut self.pool);

    self.scratch.res[..n].to_vec()
  }
}

fn benchmark_load_balancing<K, V>(b_size: usize) -> i32
where
  K: OHash + Pod + Default + std::fmt::Debug + Send + Ord,
  V: Cmov + Pod + Default + std::fmt::Debug + Send,
{
  const REPETITIONS: usize = 100;
  let mut keys = vec![K::zeroed(); b_size];
  let mut rng = rand::rng();
  rng.fill(bytemuck::cast_slice_mut::<K, u8>(&mut keys));

  let mut lbm = LoadBalancingBenchmark::<K, V>::new();
  let start_ns = current_time_ns();
  for _ in 0..REPETITIONS {
    black_box(lbm.balance_batch(black_box(&keys)));
  }
  let end_ns = current_time_ns();

  let avg_time_ns = (end_ns - start_ns) as f64 / REPETITIONS as f64;
  report_line!(
    "LOADBALANCE",
    "olabs_rostl",
    "B := {} | Key_bytes := {} | Value_bytes := {} | Shards := {} | Latency_us := {} | Throughput_qps := {}",
    b_size,
    size_of::<K>(),
    size_of::<V>(),
    LB_SHARDS,
    avg_time_ns / 1_000.0,
    (b_size as f64) * (1e9 / avg_time_ns)
  );

  0
}



/// Should take less than 1 hour to run
fn main() {
  tracing_subscriber::fmt::init();
  // UNDONE(): Should take ___ to run
  for i in 10..=28 {
    let val = 1 << i;    
    let test_name = format!("benchmark_nroram<u64,u64>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val}"), || {
      benchmark_nroram::<u64>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_nroram<u64,B448>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val}"), || {
      benchmark_nroram::<B448>(val)
    });
  }

  // UNDONE(): Should take ___ to run
  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_roram<u64,u64>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val}"), || {
      benchmark_roram::<u64>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_roram<u64,B256>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val}"), || {
      benchmark_roram::<B256>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_roram<u64,B448>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val}"), || {
      benchmark_roram::<B448>(val)
    });
  }

  // UNDONE(): Should take ___ to run
  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_umap<u64,B448>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val}"), || {
      benchmark_umap::<u64, B448>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_umap<u64,u64>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val}"), || {
      benchmark_umap::<u64, u64>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_umap<B256,B256>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val}"), || {
      benchmark_umap::<B256, B256>(val)
    });
  }

  // UNDONE(): Should take ___ to run
  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,B448>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=4096"), || {
      benchmark_sharded_umap::<u64, B448, 4096>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,B448>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=1024"), || {
      benchmark_sharded_umap::<u64, B448, 1024>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,B448>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=8192"), || {
      benchmark_sharded_umap::<u64, B448, 8192>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,B448>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=65536"), || {
      benchmark_sharded_umap::<u64, B448, 65536>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,B448>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=1048576"), || {
      benchmark_sharded_umap::<u64, B448, 1048576>(val)
    });
  }


  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,u64>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=4096"), || {
      benchmark_sharded_umap::<u64, u64, 4096>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,u64>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=1024"), || {
      benchmark_sharded_umap::<u64, u64, 1024>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,u64>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=8192"), || {
      benchmark_sharded_umap::<u64, u64, 8192>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,u64>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=65536"), || {
      benchmark_sharded_umap::<u64, u64, 65536>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<u64,u64>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=1048576"), || {
      benchmark_sharded_umap::<u64, u64, 1048576>(val)
    });
  }


  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<B256,B256>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=4096"), || {
      benchmark_sharded_umap::<B256, B256, 4096>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<B256,B256>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=1024"), || {
      benchmark_sharded_umap::<B256, B256, 1024>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<B256,B256>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=8192"), || {
      benchmark_sharded_umap::<B256, B256, 8192>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<B256,B256>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=65536"), || {
      benchmark_sharded_umap::<B256, B256, 65536>(val)
    });
  }

  for i in 10..=28 {
    let val = 1 << i;
    let test_name = format!("benchmark_sharded_umap<B256,B256>(1<<{})", i);
    run_test_forked(&test_name, &format!("N={val},batch_size=1048576"), || {
      benchmark_sharded_umap::<B256, B256, 1048576>(val)
    });
  }

  for i in 10..=20 {
    let val = 1 << i;
    let params = format!("B={val},shards={LB_SHARDS}");
    run_test_forked(&format!("benchmark_load_balancing<u64,u64>(1<<{i})"), &params, || {
      benchmark_load_balancing::<u64, u64>(val)
    });
    run_test_forked(&format!("benchmark_load_balancing<u64,B448>(1<<{i})"), &params, || {
      benchmark_load_balancing::<u64, B448>(val)
    });
    run_test_forked(&format!("benchmark_load_balancing<B256,B256>(1<<{i})"), &params, || {
      benchmark_load_balancing::<B256, B256>(val)
    });
  }



  // for i in 10..=24 {
  //   let val = 1 << i;
  //   let test_name = format!("benchmark_sharded_umap<u64,B448>(1<<{})", i);
  //   run_test_forked(&test_name, &format!("N={val},batch_size=1000"), || {
  //     benchmark_sharded_umap::<B448, 1000>(val)
  //   });
  // }


  // for i in 10..=24 {
  //   let val = 1 << i;
  //   let test_name = format!("benchmark_sharded_umap<u64,B448>(1<<{})", i);
  //   run_test_forked(&test_name, &format!("N={val},batch_size=100"), || {
  //     benchmark_sharded_umap::<B448, 100>(val)
  //   });
  // }


}