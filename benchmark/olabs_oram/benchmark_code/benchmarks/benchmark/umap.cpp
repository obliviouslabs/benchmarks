#include "./common.h"
using namespace std;

#include "odsl/omap.hpp"
#include "odsl/omap_short_kv.hpp"


template <size_t KEY_SIZE>
struct BytesHelper
{
  using type = Bytes<KEY_SIZE>;
  
  static type key_from_u64(uint64_t x) {
    type key = type::DUMMY();
    uint64_t bytes_to_copy = KEY_SIZE > 8 ? 8 : KEY_SIZE;
    for (uint64_t i = 0; i < bytes_to_copy; ++i) {
      key.data[i] = x & 0xff;
      x >>= 8;
    }
    return key;
  }
};

template <>
struct BytesHelper<8> {
  using type = uint64_t;

  static type key_from_u64(uint64_t origin) {
    return origin;
  }
};

template <>
struct BytesHelper<4> {
  using type = uint32_t;

  static type key_from_u64(uint64_t origin) {
    return origin;
  }
};


template<size_t KEY_SIZE, size_t VAL_SIZE>
using OMapShortKv_t = ODSL::OHashMap<typename BytesHelper<KEY_SIZE>::type, typename BytesHelper<VAL_SIZE>::type, ODSL::ObliviousLevel::FULL_OBLIVIOUS, uint32_t>;

template<size_t KEY_SIZE, size_t VAL_SIZE>
using OMap_t = ODSL::OMap<typename BytesHelper<KEY_SIZE>::type, typename BytesHelper<VAL_SIZE>::type, uint32_t>;

static constexpr uint64_t UNSHARDED_MAX_LOOKUPS = 2000000;
static constexpr uint64_t UNSHARDED_MIN_LOOKUPS = 4096;

static inline void pick_unsharded_query_mix(
    uint64_t N, uint64_t& success_queries, uint64_t& fail_queries) {
  const uint64_t capacity = N * 5 / 4;
  uint64_t total_queries = capacity;
  if (total_queries > UNSHARDED_MAX_LOOKUPS) {
    total_queries = UNSHARDED_MAX_LOOKUPS;
  }
  if (total_queries < UNSHARDED_MIN_LOOKUPS) {
    total_queries = capacity;
  }
  success_queries = (total_queries * 4) / 5;
  fail_queries = total_queries - success_queries;
}

// int benchmark_one_with_initializer(uint64_t N);

template<size_t KEY_SIZE, size_t VAL_SIZE>
int benchmark_umap_shortkv(uint64_t N) {

  // Create and initialize a hashtable
  uint64_t cap = N * 5 / 4; // So it multiplies to get the 80%;
  int memBefore = getMemValue();
  uint64_t start_ns_create = current_time_ns();

  cout << "N: " << N << endl;
  cout << "Creating ORAM with capacity " << cap << endl;
  OMapShortKv_t<KEY_SIZE,VAL_SIZE> oram = OMapShortKv_t<KEY_SIZE,VAL_SIZE>(cap);
  cout << "Initializing ORAM" << endl;
  // oram.Init();
  cout << "ORAM initialized" << endl;
  typename OMapShortKv_t<KEY_SIZE,VAL_SIZE>::InitContext* init =
      oram.NewInitContext(MAX_CACHE_SIZE);

  uint64_t mod = (N / 20) > 0 ? (N / 20) : 1;
  for (uint64_t i = 0; i < N; i++) {
    if (i % mod == 0)
    {
      BETTER_TEST_LOG("block %zu/%zu", i, N);
    }
    typename BytesHelper<KEY_SIZE>::type key = BytesHelper<KEY_SIZE>::key_from_u64(i);
    typename BytesHelper<VAL_SIZE>::type val = BytesHelper<VAL_SIZE>::key_from_u64(i & 0xff);
    init->Insert(key, val);
    // oram.OInsert(key, val);
  }

  cout << "Finalizing ORAM" << endl;

  init->Finalize();
  delete init;
  BETTER_TEST_LOG("ORAM initialition completed");

  uint64_t end_ns_create = current_time_ns();

  uint64_t success_queries = 0;
  uint64_t fail_queries = 0;
  pick_unsharded_query_mix(N, success_queries, fail_queries);

  uint64_t total_queries = success_queries + fail_queries;

  uint64_t start_ns_success = current_time_ns();
  for (uint64_t i=0; i<success_queries; i++) {
    typename BytesHelper<KEY_SIZE>::type key = BytesHelper<KEY_SIZE>::key_from_u64(i % N);
    typename BytesHelper<VAL_SIZE>::type val;
    oram.Find(key, val);
  }
  uint64_t end_ns_success = current_time_ns();

  uint64_t start_ns_fail = current_time_ns();
  for (uint64_t i=0; i<fail_queries; i++) {
    typename BytesHelper<KEY_SIZE>::type key = BytesHelper<KEY_SIZE>::key_from_u64(N + (i % (cap - N)));
    typename BytesHelper<VAL_SIZE>::type val;
    oram.Find(key, val);
  }
  uint64_t end_ns_fail = current_time_ns();


  int memAfter = getMemValue();

  double total_ns_success = (double)(end_ns_success - start_ns_success);
  double avg_ns_success = total_ns_success / (double)success_queries;

  double total_ns_fail = (double)(end_ns_fail - start_ns_fail);
  double avg_ns_fail = total_ns_fail / (double)fail_queries;
  double avg_ns_avg = (total_ns_success + total_ns_fail) / (double)total_queries;

  REPORT_LINE("UnorderedMap", "olabs_oram_shortkv", "N:=%zu | Key_bytes := %zu | Value_bytes := %zu | fill:=0.8 | Initialization_time_us := %.2f | Get_latency_us := %.2f | Get_throughput_qps := %.2f | Memory_kb := %d", N, KEY_SIZE, VAL_SIZE, (end_ns_create - start_ns_create) / 1000.0, avg_ns_avg / 1000.0, 1000000000.0 / avg_ns_avg, memAfter - memBefore);

  return 0;
}

template<size_t KEY_SIZE, size_t VAL_SIZE>
int benchmark_umap(uint64_t N) {
  // Create and initialize a hashtable
  uint64_t cap = N * 5 / 4; // So it multiplies to get the 80%;
  int memBefore = getMemValue();
  uint64_t start_ns_create = current_time_ns();

  cout << "N: " << N << endl;
  cout << "Creating ORAM with capacity " << cap << endl;
  OMap_t<KEY_SIZE,VAL_SIZE> oram = OMap_t<KEY_SIZE,VAL_SIZE>(cap);
  cout << "Initializing ORAM" << endl;
  typename OMap_t<KEY_SIZE,VAL_SIZE>::InitContext* init =
      oram.NewInitContext(MAX_CACHE_SIZE);

  uint64_t mod = (N / 20) > 0 ? (N / 20) : 1;
  for (uint64_t i = 0; i < N; i++) {
    if (i % mod == 0)
    {
      BETTER_TEST_LOG("block %zu/%zu", i, N);
    }
    typename BytesHelper<KEY_SIZE>::type key = BytesHelper<KEY_SIZE>::key_from_u64(i);
    typename BytesHelper<VAL_SIZE>::type val = BytesHelper<VAL_SIZE>::key_from_u64(i & 0xff);
    init->Insert(key, val);
  }
  cout << "Finalizing ORAM" << endl;
  init->Finalize();
  delete init;
  BETTER_TEST_LOG("ORAM initialition completed");

  uint64_t end_ns_create = current_time_ns();

  uint64_t success_queries = 0;
  uint64_t fail_queries = 0;
  pick_unsharded_query_mix(N, success_queries, fail_queries);
  uint64_t total_queries = success_queries + fail_queries;

  uint64_t start_ns_success = current_time_ns();
  for (uint64_t i=0; i<success_queries; i++) {
    typename BytesHelper<KEY_SIZE>::type key = BytesHelper<KEY_SIZE>::key_from_u64(i % N);
    typename BytesHelper<VAL_SIZE>::type val;
    oram.Find(key, val);
  }
  uint64_t end_ns_success = current_time_ns();

  uint64_t start_ns_fail = current_time_ns();
  for (uint64_t i=0; i<fail_queries; i++) {
    typename BytesHelper<KEY_SIZE>::type key = BytesHelper<KEY_SIZE>::key_from_u64(N + (i % (cap - N)));
    typename BytesHelper<VAL_SIZE>::type val;
    oram.Find(key, val);
  }
  uint64_t end_ns_fail = current_time_ns();


  int memAfter = getMemValue();

  double total_ns_success = (double)(end_ns_success - start_ns_success);
  double avg_ns_success = total_ns_success / (double)success_queries;

  double total_ns_fail    = (double)(end_ns_fail - start_ns_fail);
  double avg_ns_fail      = total_ns_fail / (double)fail_queries;
  double avg_ns_avg       = (total_ns_success + total_ns_fail) / (double)total_queries;

  REPORT_LINE("UnorderedMap", "olabs_oram", "N:=%zu | Key_bytes := %zu | Value_bytes := %zu | fill:=0.8 | Initialization_time_us := %.2f | Get_latency_us := %.2f | Get_throughput_qps := %.2f | Memory_kb := %d", N, KEY_SIZE, VAL_SIZE, (end_ns_create - start_ns_create) / 1000.0, avg_ns_avg / 1000.0, 1000000000.0 / avg_ns_avg, memAfter - memBefore);

  return 0;
}

/// Should take less than 9h to run
/// UNDONE(): remove unecessary tests
int main() {
  // // Should take 1h30 to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED((benchmark_umap<8,8>(1ULL<<i)), "N=%llu", 1ULL<<i);
  }

  // // Should take 1h30 to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED((benchmark_umap<8,56>(1ULL<<i)), "N=%llu", 1ULL<<i);
  }

  // Should take 1h30 to run
  for (uint64_t i = 10; i<=28; i++) {
    RUN_TEST_FORKED((benchmark_umap<32,32>(1ULL<<i)), "N=%llu", 1ULL<<i);
  }

  // Should take 1h30 to run
  // for (uint64_t i = 10; i<=28; i++) {
  //   RUN_TEST_FORKED((benchmark_umap_shortkv<8,8>(1ULL<<i)), "N=%llu", 1ULL<<i);
  // }

  // // // Should take 1h30 to run
  // for (uint64_t i = 10; i<=28; i++) {
  //   RUN_TEST_FORKED((benchmark_umap_shortkv<32,32>(1ULL<<i)), "N=%llu", 1ULL<<i);
  // }

  // // // Should take 1h30 to run
  // for (uint64_t i = 10; i<=28; i++) {
  //   RUN_TEST_FORKED((benchmark_umap_shortkv<8,56>(1ULL<<i)), "N=%llu", 1ULL<<i);
  // }

  return 0;
}
