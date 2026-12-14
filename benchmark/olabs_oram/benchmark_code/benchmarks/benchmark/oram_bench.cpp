#include "./common.h"
using namespace std;

#include "odsl/omap.hpp"
#include "odsl/omap_short_kv.hpp"
#include "algorithm/element.hpp"
#include "odsl/adaptive_oram.hpp"
#include "odsl/page_oram.hpp"
#include "odsl/recursive_oram.hpp"

const uint64_t NUM_ACCESSES = 2000000;


template<typename K, typename V>
int benchmark_nroram(uint64_t N) {
  long memBefore = getMemValue();
  fastrng_t rng = fastrng_init();
  uint64_t start_ns_create = current_time_ns();
  ODSL::CircuitORAM::ORAM<V, 2, 20, uint32_t, K, 4096, false, 2, 1>
      oram(N);
  oram.Write(0, V{});
  uint64_t end_ns_create = current_time_ns();

  const uint64_t num_leaves = (N + 1) / 2;

  uint64_t start_ns_query = current_time_ns();
  for (uint64_t i = 0; i < NUM_ACCESSES; i++) {
    V val;
    uint32_t readPos = fastrng_next(&rng) % num_leaves;
    oram.Read(readPos, 0, val);
    DO_NOT_OPTIMIZE(val);
  }
  uint64_t end_ns_query = current_time_ns();
  long memAfter = getMemValue();

  double avg_ns = (double)(end_ns_query - start_ns_query) / NUM_ACCESSES;

  REPORT_LINE("NRORAM", "olabs_oram", "N:=%zu | Key_bytes := %zu | Value_bytes := %zu | Initialization_zeroed_time_us := %.2f | Read_latency_us := %.2f | Read_throughput_qps := %.2f | Memory_kb := %ld", N, sizeof(K), sizeof(V), (end_ns_create - start_ns_create) / 1000.0, avg_ns / 1000.0, 1000000000.0 / avg_ns, memAfter - memBefore);
  return 0;
}

template <typename V>
int benchmark_roram(uint64_t N) {
  long memBefore = getMemValue();
  fastrng_t rng = fastrng_init();
  uint64_t start_ns_create = current_time_ns();
  ODSL::RecursiveORAM<V> oram(N);
  oram.InitDefault(V{});
  uint64_t end_ns_create = current_time_ns();

  uint64_t start_ns_query = current_time_ns();
  for (uint64_t i = 0; i < NUM_ACCESSES; i++) {
    V val;
    uint64_t addr = fastrng_next(&rng) % N;
    oram.Read(addr, val);
    DO_NOT_OPTIMIZE(val);
  }
  uint64_t end_ns_query = current_time_ns();
  long memAfter = getMemValue();
  double avg_ns = (double)(end_ns_query - start_ns_query) / NUM_ACCESSES;
  REPORT_LINE("RORAM", "olabs_oram", "N:=%zu | Key_bytes := 8 | Value_bytes := %zu | Initialization_zeroed_time_us := %.2f | Read_latency_us := %.2f | Read_throughput_qps := %.2f | Memory_kb := %ld", N, sizeof(V), (end_ns_create - start_ns_create) / 1000.0, avg_ns / 1000.0, 1000000000.0 / avg_ns, memAfter - memBefore);

  return 0;
}



int main() {
  // Should take 1min to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED( (benchmark_nroram<uint32_t,uint32_t>(1ULL<<i)), "N=%llu", 1ULL<<i );
  }

  // Should take 1min to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED( (benchmark_nroram<uint32_t,uint64_t>(1ULL<<i)), "N=%llu", 1ULL<<i );
  }

  // Should take 1min to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED( (benchmark_nroram<uint64_t,uint64_t>(1ULL<<i)), "N=%llu", 1ULL<<i );
  }

  // Should take 1min to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED( (benchmark_nroram<uint64_t,Bytes<56>>(1ULL<<i)), "N=%llu", 1ULL<<i );
  }

  // Should take 3min to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED((benchmark_roram<uint64_t>(1ULL<<i)), "N=%llu", 1ULL<<i);
  }

  // Should take 3min to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED((benchmark_roram<Bytes<32>>(1ULL<<i)), "N=%llu", 1ULL<<i);
  }

  // Should take 3min to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED((benchmark_roram<Bytes<56>>(1ULL<<i)), "N=%llu", 1ULL<<i);
  }

  return 0;
}