#!/usr/bin/env -S uv run python3
# /// script
# requires-python = ">=3.8"
# dependencies = [
#   "matplotlib",
#   "pandas",
#   "numpy",
# ]
# ///
"""Generate the open-loop ramp latency-vs-throughput figure (neOMAP paper style)."""

import argparse
import json
import math
from pathlib import Path
import re

import matplotlib as mpl
mpl.use('Agg')
import matplotlib.pyplot as plt
from matplotlib.lines import Line2D
from matplotlib.patches import Patch
import numpy as np
import pandas as pd


REPO_ROOT = Path(__file__).resolve().parents[1]

# Colorblind-safe Okabe-Ito palette (matching ../olabs-oram/gen_figures/scripts/utils.py).
PALETTE = {
  'vermillion': '#D55E00',
  'orange': '#E69F00',
  'blue': '#0072B2',
  'sky_blue': '#56B4E9',
  'green': '#009E73',
  'purple': '#CC79A7',
  'yellow': '#F0E442',
  'black': '#000000',
}

RAMP_CACHE_SCHEMA_VERSION = 6
RAMP_CSV_CHUNK_ROWS = 2_000_000
RAMP_SAMPLES_PER_PHASE = 100_000
RAMP_DISPLAY_STRIDE = 3
RAMP_NEOMAP_TAIL_STRIDE = 2
RAMP_NEOMAP_DENSE_TAIL_POINTS = 6
RAMP_H2O2_DISPLAY_STRIDE = 2
RAMP_H2O2_LOW_THROUGHPUT_POINTS = 4
RAMP_H2O2_TAIL_QPS = 40_000
RAMP_FIGSIZE = (6.4, 5.8)
RAMP_FONT_SIZE = 14
RAMP_LABEL_FONT_SIZE = 14
RAMP_LEGEND_FONT_SIZE = 12
RAMP_MAX_LATENCY_MS = 1_000_000
RAMP_LINE_LIGHTEN_FRACTION = 0.60

RAMP_IMPLEMENTATION_ORDER = [
  'olabs_oram',
  'olabs_oram_sharded',
  'olabs_rostl',
  'olabs_rostl_sharded',
  'h2o2_oram',
  'signal_icelake',
  'signal_jasmine',
  'sonic',
  'mc_oblivious',
]
RAMP_IMPLEMENTATION_LABELS = {
  'olabs_oram': 'neOMAP-seq',
  'olabs_oram_sharded': 'neOMAP-batch',
  'olabs_rostl': 'rostl-seq',
  'olabs_rostl_sharded': 'rostl-sharded',
  'h2o2_oram': '$\\mathrm{H_{2}O_{2}}$',
  'signal_icelake': 'Signal-seq',
  'signal_jasmine': 'Signal-Jasmine',
  'sonic': 'SONIC',
  'mc_oblivious': 'mc_oblivious',
}
RAMP_IMPLEMENTATION_COLORS = {
  'olabs_oram': PALETTE['vermillion'],
  'olabs_oram_sharded': PALETTE['orange'],
  'olabs_rostl': PALETTE['purple'],
  'olabs_rostl_sharded': PALETTE['sky_blue'],
  'h2o2_oram': PALETTE['green'],
  'signal_icelake': PALETTE['blue'],
  'signal_jasmine': PALETTE['black'],
  'sonic': PALETTE['black'],
  'mc_oblivious': PALETTE['yellow'],
}
RAMP_IMPLEMENTATION_HATCHES = {
  'olabs_oram': '\\\\',
  'olabs_oram_sharded': '..',
  'olabs_rostl': '++',
  'olabs_rostl_sharded': '--',
  'h2o2_oram': '//',
  'signal_icelake': 'xx',
  'signal_jasmine': '||',
  'sonic': '||',
  'mc_oblivious': 'oo',
}
RAMP_DIR_RE = re.compile(r'^ramp_latency_(?P<timestamp>\d+)$')


def _ramp_line_color(color):
  """Blend a box-plot color toward white for its corresponding mean line."""
  rgb = np.asarray(mpl.colors.to_rgb(color))
  return tuple(rgb + (1.0 - rgb) * RAMP_LINE_LIGHTEN_FRACTION)


def _ramp_meta_path(csv_path: Path) -> Path:
  return Path(f'{csv_path}.meta.json')


def _ramp_cache_path(csv_path: Path) -> Path:
  return Path(f'{csv_path}.phase-summary.json')


def _ramp_source_signature(csv_path: Path, meta_path: Path) -> dict:
  csv_stat = csv_path.stat()
  meta_stat = meta_path.stat()
  return {
    'csv_size': csv_stat.st_size,
    'csv_mtime_ns': csv_stat.st_mtime_ns,
    'meta_size': meta_stat.st_size,
    'meta_mtime_ns': meta_stat.st_mtime_ns,
  }


def _load_ramp_cache(csv_path: Path, meta_path: Path):
  cache_path = _ramp_cache_path(csv_path)
  if not cache_path.is_file():
    return None
  try:
    with open(cache_path, 'r') as f:
      cache = json.load(f)
  except (OSError, ValueError):
    return None
  if cache.get('schema_version') != RAMP_CACHE_SCHEMA_VERSION:
    return None
  if cache.get('samples_per_phase') != RAMP_SAMPLES_PER_PHASE:
    return None
  if (
      csv_path.is_file()
      and cache.get('source') != _ramp_source_signature(csv_path, meta_path)
  ):
    return None
  return pd.DataFrame(cache['phases'])


def _write_ramp_cache(
    csv_path: Path, meta_path: Path, phase_data: pd.DataFrame) -> None:
  cache_path = _ramp_cache_path(csv_path)
  temporary_path = Path(f'{cache_path}.tmp')
  cache = {
    'schema_version': RAMP_CACHE_SCHEMA_VERSION,
    'samples_per_phase': RAMP_SAMPLES_PER_PHASE,
    'source': _ramp_source_signature(csv_path, meta_path),
    'phases': phase_data.to_dict(orient='records'),
  }
  with open(temporary_path, 'w') as f:
    json.dump(cache, f, indent=2)
    f.write('\n')
  temporary_path.replace(cache_path)


def _splitmix64(values: np.ndarray) -> np.ndarray:
  """Return deterministic, well-mixed uint64 values for phase sampling."""
  with np.errstate(over='ignore'):
    mixed = values + np.uint64(0x9E3779B97F4A7C15)
    mixed = (mixed ^ (mixed >> np.uint64(30))) * np.uint64(0xBF58476D1CE4E5B9)
    mixed = (mixed ^ (mixed >> np.uint64(27))) * np.uint64(0x94D049BB133111EB)
    return mixed ^ (mixed >> np.uint64(31))


def _validate_ramp_metadata(metadata: dict, meta_path: Path) -> None:
  required = {
    'implementation',
    'workload',
    'map_size',
    'queries',
    'phase_queries',
    'calibration_qps',
    'start_fraction',
    'step_fraction',
  }
  missing = required.difference(metadata)
  if missing:
    raise ValueError(
      f'Ramp metadata {meta_path} is missing fields: {sorted(missing)}'
    )
  if metadata['workload'] != 'ramp':
    raise ValueError(
      f"Ramp plot does not support workload={metadata['workload']!r} "
      f'in {meta_path}'
    )
  if int(metadata['queries']) <= 0 or int(metadata['phase_queries']) <= 0:
    raise ValueError(f'Ramp metadata has invalid query counts in {meta_path}')


def _aggregate_ramp_csv(csv_path: Path, metadata: dict) -> pd.DataFrame:
  total_queries = int(metadata['queries'])
  phase_queries = int(metadata['phase_queries'])
  phase_count = math.ceil(total_queries / phase_queries)
  counts = np.zeros(phase_count, dtype=np.int64)
  latency_sums_ns = np.zeros(phase_count, dtype=np.float64)
  latency_squared_sums_ns2 = np.zeros(phase_count, dtype=np.float64)
  maximum_latency_ns = np.zeros(phase_count, dtype=np.uint64)
  latency_samples = [[] for _ in range(phase_count)]
  expected_query_id = 0
  progress_interval = max(phase_queries, 25_000_000)
  next_progress = progress_interval

  print(
    f'Aggregating {csv_path.name} '
    f'({csv_path.stat().st_size / (1024 ** 3):.1f} GiB) in chunks...',
    flush=True,
  )
  chunks = pd.read_csv(
    csv_path,
    usecols=['query_id', 'incoming_ns', 'responded_ns'],
    dtype={
      'query_id': np.uint64,
      'incoming_ns': np.uint64,
      'responded_ns': np.uint64,
    },
    chunksize=RAMP_CSV_CHUNK_ROWS,
  )
  for chunk in chunks:
    query_ids = chunk['query_id'].to_numpy(dtype=np.uint64, copy=False)
    incoming_ns = chunk['incoming_ns'].to_numpy(dtype=np.uint64, copy=False)
    responded_ns = chunk['responded_ns'].to_numpy(dtype=np.uint64, copy=False)
    if len(query_ids) == 0:
      continue
    if (
        int(query_ids[0]) != expected_query_id
        or int(query_ids[-1]) - int(query_ids[0]) + 1 != len(query_ids)
    ):
      raise ValueError(
        f'Ramp CSV query IDs are not contiguous near row '
        f'{expected_query_id} in {csv_path}'
      )
    if np.any(responded_ns < incoming_ns):
      raise ValueError(
        f'Ramp CSV has a response before its request near row '
        f'{expected_query_id} in {csv_path}'
      )

    phases = (query_ids // np.uint64(phase_queries)).astype(np.int64)
    if int(phases[-1]) >= phase_count:
      raise ValueError(f'Ramp CSV contains more queries than {metadata["queries"]}')
    latencies_ns = responded_ns - incoming_ns
    counts += np.bincount(phases, minlength=phase_count)
    latency_sums_ns += np.bincount(
      phases,
      weights=latencies_ns.astype(np.float64),
      minlength=phase_count,
    )
    latency_squared_sums_ns2 += np.bincount(
      phases,
      weights=np.square(latencies_ns.astype(np.float64)),
      minlength=phase_count,
    )
    np.maximum.at(maximum_latency_ns, phases, latencies_ns)

    if phase_queries <= RAMP_SAMPLES_PER_PHASE:
      sample_mask = np.ones(len(query_ids), dtype=bool)
    else:
      sample_probability = RAMP_SAMPLES_PER_PHASE / phase_queries
      threshold = np.uint64(
        sample_probability * np.iinfo(np.uint64).max
      )
      sample_mask = _splitmix64(query_ids) <= threshold
    for phase in np.unique(phases[sample_mask]):
      phase_mask = sample_mask & (phases == phase)
      latency_samples[int(phase)].append(latencies_ns[phase_mask].copy())

    expected_query_id += len(query_ids)
    if expected_query_id >= next_progress:
      print(
        f'  {csv_path.name}: {expected_query_id:,}/{total_queries:,} rows',
        flush=True,
      )
      next_progress += progress_interval

  if expected_query_id != total_queries:
    raise ValueError(
      f'Ramp CSV {csv_path} has {expected_query_id} rows; '
      f'metadata declares {total_queries}'
    )

  rows = []
  for phase in range(phase_count):
    if counts[phase] == 0:
      continue
    samples = np.concatenate(latency_samples[phase])
    if len(samples) == 0:
      raise ValueError(f'Ramp phase {phase} has no latency sample in {csv_path}')
    percentiles = np.percentile(
      samples.astype(np.float64), [1, 5, 10, 25, 50, 75, 90, 95, 99, 99.9]
    )
    target_qps = float(metadata['calibration_qps']) * (
      float(metadata['start_fraction'])
      + float(metadata['step_fraction']) * phase
    )
    mean_latency_ns = latency_sums_ns[phase] / counts[phase]
    variance_latency_ns2 = max(
      latency_squared_sums_ns2[phase] / counts[phase]
      - mean_latency_ns ** 2,
      0.0,
    )
    rows.append({
      'phase': phase,
      'offered_qps': target_qps,
      'queries': int(counts[phase]),
      'mean_latency_ms': mean_latency_ns / 1_000_000.0,
      'stddev_latency_ms': math.sqrt(variance_latency_ns2) / 1_000_000.0,
      'p1_latency_ms': percentiles[0] / 1_000_000.0,
      'p5_latency_ms': percentiles[1] / 1_000_000.0,
      'p10_latency_ms': percentiles[2] / 1_000_000.0,
      'p25_latency_ms': percentiles[3] / 1_000_000.0,
      'p50_latency_ms': percentiles[4] / 1_000_000.0,
      'p75_latency_ms': percentiles[5] / 1_000_000.0,
      'p90_latency_ms': percentiles[6] / 1_000_000.0,
      'p95_latency_ms': percentiles[7] / 1_000_000.0,
      'p99_latency_ms': percentiles[8] / 1_000_000.0,
      'p999_latency_ms': percentiles[9] / 1_000_000.0,
      'max_latency_ms': float(maximum_latency_ns[phase]) / 1_000_000.0,
      'sample_queries': len(samples),
    })
  return pd.DataFrame(rows)


def _load_or_aggregate_ramp_csv(csv_path: Path):
  meta_path = _ramp_meta_path(csv_path)
  if not meta_path.is_file():
    print(f'Skipping ramp CSV without metadata: {csv_path}', flush=True)
    return None
  with open(meta_path, 'r') as f:
    metadata = json.load(f)
  _validate_ramp_metadata(metadata, meta_path)
  phase_data = _load_ramp_cache(csv_path, meta_path)
  if phase_data is None:
    if not csv_path.is_file():
      print(
        f'Skipping ramp metadata without a usable phase summary or raw CSV: '
        f'{meta_path}',
        flush=True,
      )
      return None
    phase_data = _aggregate_ramp_csv(csv_path, metadata)
    _write_ramp_cache(csv_path, meta_path, phase_data)
  else:
    print(f'Using cached ramp summary for {csv_path.name}', flush=True)
  return metadata, phase_data


def _ramp_display_indices(
    implementation: str, offered_qps: np.ndarray) -> np.ndarray:
  """Thin plot glyphs while preserving the curve and important endpoints."""
  point_count = len(offered_qps)
  if point_count <= 2:
    return np.arange(point_count)

  first_thinned_point = 0
  display_stride = RAMP_DISPLAY_STRIDE
  if implementation == 'h2o2_oram':
    first_thinned_point = min(
      RAMP_H2O2_LOW_THROUGHPUT_POINTS, point_count
    )
    display_stride = RAMP_H2O2_DISPLAY_STRIDE
    indices = list(range(first_thinned_point))
    indices.extend(range(first_thinned_point, point_count, display_stride))
    low_throughput_indices = np.flatnonzero(
      offered_qps < RAMP_H2O2_TAIL_QPS
    )
    if len(low_throughput_indices) >= 2:
      indices.append(int(low_throughput_indices[-2]))
  else:
    previous_density_indices = list(range(
      0, point_count, RAMP_NEOMAP_TAIL_STRIDE
    ))
    if previous_density_indices[-1] != point_count - 1:
      previous_density_indices.append(point_count - 1)
    dense_tail_indices = previous_density_indices[
      -RAMP_NEOMAP_DENSE_TAIL_POINTS:
    ]
    dense_tail_start = dense_tail_indices[0]
    indices = list(range(0, dense_tail_start, display_stride))
    indices.extend(dense_tail_indices)
  if indices[-1] != point_count - 1:
    indices.append(point_count - 1)
  return np.asarray(sorted(set(indices)), dtype=np.int64)


def discover_ramp_meta_files(logs_root: Path = REPO_ROOT / 'logs') -> list[Path]:
  """Select the latest ramp_latency_<timestamp> run for each (implementation, map_size)."""
  if not logs_root.is_dir():
    return []
  candidates = []
  for path in logs_root.glob('ramp_latency_*'):
    match = RAMP_DIR_RE.fullmatch(path.name)
    if path.is_dir() and match:
      candidates.append((int(match.group('timestamp')), path))

  latest_by_key = {}
  for _, folder in sorted(candidates):
    for meta_path in sorted(folder.glob('*.csv.meta.json')):
      try:
        with open(meta_path, 'r') as f:
          metadata = json.load(f)
        if metadata.get('workload') != 'ramp':
          continue
        key = (metadata['implementation'], int(metadata['map_size']))
      except (OSError, ValueError, KeyError, TypeError):
        continue
      latest_by_key[key] = meta_path

  return [latest_by_key[key] for key in sorted(latest_by_key)]


def draw_ramp_latency_throughput(
    target_path=None,
    output_pdf: Path = REPO_ROOT / 'figures/pdf/Ramp_-_Latency_vs_Throughput.pdf',
    output_png: Path | None = REPO_ROOT / 'figures/Ramp_-_Latency_vs_Throughput.png'):
  """Draw p25-to-p75 boxes with median lines and p1-to-p99 caps."""
  if target_path is None:
    meta_files = discover_ramp_meta_files()
  else:
    if isinstance(target_path, (str, Path)):
      target_paths = [Path(target_path)]
    else:
      target_paths = [Path(path) for path in target_path]
    available_paths = []
    for path in target_paths:
      if path.is_dir():
        available_paths.append(path)
      else:
        print(f'Ramp results not found at {path}; ignoring that run')
    meta_files = [
      path
      for folder in available_paths
      for path in sorted(folder.glob('*.csv.meta.json'))
    ]

  if not meta_files:
    print('No ramp metadata files found; skipping ramp figure')
    return None

  raw_series = []
  for meta_path in meta_files:
    csv_path = Path(str(meta_path)[:-len('.meta.json')])
    loaded = _load_or_aggregate_ramp_csv(csv_path)
    if loaded is not None:
      metadata, phase_data = loaded
      raw_series.append((csv_path, metadata, phase_data))
  if not raw_series:
    print('No usable ramp phase summaries or CSV files found; skipping figure')
    return None

  # When explicit directories are passed, retain only the latest run per
  # (implementation, map_size) so reruns replace older revisions cleanly.
  grouped_series = {}
  for csv_path, metadata, phase_data in raw_series:
    key = (metadata['implementation'], int(metadata['map_size']))
    grouped_series[key] = ([csv_path], metadata, phase_data)

  order_rank = {name: idx for idx, name in enumerate(RAMP_IMPLEMENTATION_ORDER)}
  series = sorted(
    grouped_series.values(),
    key=lambda item: (
      order_rank.get(item[1]['implementation'], len(order_rank)),
      item[1]['implementation'],
      int(item[1]['map_size']),
    ),
  )

  implementation_counts = {}
  for _, metadata, _ in series:
    implementation = metadata['implementation']
    implementation_counts[implementation] = (
      implementation_counts.get(implementation, 0) + 1
    )

  fallback_colors = list(PALETTE.values())
  plt.close('all')
  fig, ax = plt.subplots(figsize=RAMP_FIGSIZE)
  x_values = []
  lower_latency_values = []
  legend_handles = []
  for idx, (_, metadata, phase_data) in enumerate(series):
    implementation = metadata['implementation']
    label = RAMP_IMPLEMENTATION_LABELS.get(implementation, implementation)
    if implementation_counts[implementation] > 1:
      label = f'{label} ($N={int(metadata["map_size"]):,}$)'
    color = RAMP_IMPLEMENTATION_COLORS.get(
      implementation, fallback_colors[idx % len(fallback_colors)]
    )
    line_color = _ramp_line_color(color)
    phase_data = phase_data.sort_values('offered_qps')
    mean_latency_ms = phase_data['mean_latency_ms'].to_numpy()
    p1_latency_ms = phase_data['p1_latency_ms'].to_numpy()
    p25_latency_ms = phase_data['p25_latency_ms'].to_numpy()
    p50_latency_ms = phase_data['p50_latency_ms'].to_numpy()
    p75_latency_ms = phase_data['p75_latency_ms'].to_numpy()
    p99_latency_ms = phase_data['p99_latency_ms'].to_numpy()
    offered_qps = phase_data['offered_qps'].to_numpy()
    display_indices = _ramp_display_indices(implementation, offered_qps)
    displayed_p1 = p1_latency_ms[display_indices]
    displayed_p25 = p25_latency_ms[display_indices]
    displayed_p50 = p50_latency_ms[display_indices]
    displayed_p75 = p75_latency_ms[display_indices]
    displayed_p99 = p99_latency_ms[display_indices]
    x_values.append(offered_qps)
    lower_latency_values.append(p1_latency_ms)
    ax.plot(
      offered_qps,
      mean_latency_ms,
      color=line_color,
      linewidth=1.0,
      zorder=1,
    )
    hatch = RAMP_IMPLEMENTATION_HATCHES.get(implementation)
    box_stats = [
      {
        'whislo': p1,
        'q1': p25,
        'med': p50,
        'q3': p75,
        'whishi': p99,
        'fliers': [],
      }
      for p1, p25, p50, p75, p99 in zip(
        displayed_p1,
        displayed_p25,
        displayed_p50,
        displayed_p75,
        displayed_p99,
      )
    ]
    ax.bxp(
      box_stats,
      positions=offered_qps[display_indices],
      widths=offered_qps[display_indices] * 0.045,
      showfliers=False,
      patch_artist=True,
      manage_ticks=False,
      boxprops={
        'facecolor': mpl.colors.to_rgba(color, 0.20),
        'edgecolor': color,
        'linewidth': 1.2,
        'hatch': hatch,
      },
      medianprops={'color': color, 'linewidth': 1.8},
      whiskerprops={'color': color, 'linewidth': 1.0},
      capprops={'color': color, 'linewidth': 1.0},
    )
    legend_handles.append(Patch(
      facecolor=mpl.colors.to_rgba(color, 0.20),
      edgecolor=color,
      linewidth=1.2,
      hatch=hatch,
      label=label,
    ))

  legend_handles.append(Line2D(
    [0], [0],
    color='black',
    linewidth=1.0,
    label='Mean',
  ))

  ax.set_xlabel('Offered throughput (queries/s)', fontsize=RAMP_LABEL_FONT_SIZE)
  ax.set_ylabel('End-to-end latency (ms)', fontsize=RAMP_LABEL_FONT_SIZE)
  ax.set_xscale('log')
  ax.set_yscale('log')
  all_x_values = np.concatenate(x_values)
  all_lower_latency_values = np.concatenate(lower_latency_values)
  x_lower = all_x_values.min() / 1.15
  x_upper = all_x_values.max() * 1.15
  ax.set_xlim(x_lower, x_upper)
  ax.set_ylim(
    all_lower_latency_values.min() / 1.2,
    RAMP_MAX_LATENCY_MS,
  )
  throughput_ticks = [
    tick for tick in [5_000, 10_000, 20_000, 40_000, 100_000, 200_000, 400_000, 1_000_000]
    if x_lower <= tick <= x_upper
  ]
  ax.set_xticks(throughput_ticks)
  ax.set_xticklabels([
    f'{tick // 1_000_000}M' if tick >= 1_000_000 else f'{tick // 1_000}k'
    for tick in throughput_ticks
  ])
  ax.tick_params(axis='both', which='major', labelsize=RAMP_FONT_SIZE)
  ax.tick_params(axis='x', which='minor', labelbottom=False)
  ax.grid(False)
  ax.legend(
    handles=legend_handles,
    loc='upper right',
    fontsize=RAMP_LEGEND_FONT_SIZE,
    borderpad=0.3,
    labelspacing=0.22,
    handletextpad=0.4,
    borderaxespad=0.3,
  )
  fig.tight_layout(pad=0.3)

  output_pdf = Path(output_pdf)
  output_pdf.parent.mkdir(parents=True, exist_ok=True)
  fig.savefig(output_pdf)
  if output_png is not None:
    output_png = Path(output_png)
    output_png.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(output_png, dpi=300)
  plt.close(fig)
  print(f'Saved ramp latency-throughput figure to {output_pdf}', flush=True)
  if output_png is not None:
    print(f'Saved ramp latency-throughput PNG to {output_png}', flush=True)
  return output_pdf


def main():
  parser = argparse.ArgumentParser(description=__doc__)
  parser.add_argument(
    'dirs',
    nargs='*',
    help='optional ramp_latency_* directories (defaults to latest run per implementation in logs/)',
  )
  parser.add_argument(
    '--output-pdf',
    type=Path,
    default=REPO_ROOT / 'figures/pdf/Ramp_-_Latency_vs_Throughput.pdf',
  )
  parser.add_argument(
    '--output-png',
    type=Path,
    default=REPO_ROOT / 'figures/Ramp_-_Latency_vs_Throughput.png',
  )
  args = parser.parse_args()
  draw_ramp_latency_throughput(
    args.dirs or None,
    output_pdf=args.output_pdf,
    output_png=args.output_png,
  )


if __name__ == '__main__':
  main()
