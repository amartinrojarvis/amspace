#!/usr/bin/env python3
"""Read local diagnostic output. Does not launch AMSpace or inspect the desktop."""
import argparse
import json
import math
import statistics
from collections import defaultdict
from pathlib import Path


def percentiles(values):
    ordered = sorted(values)
    return {f"p{p}_ms": round(ordered[math.ceil(len(values) * p / 100) - 1], 3)
            for p in (50, 95, 99)}


def trace_summary(path):
    sources, counts = defaultdict(list), []
    for line in Path(path).read_text().splitlines():
        if line.startswith("AMSPACE_TRACE "):
            row = json.loads(line.removeprefix("AMSPACE_TRACE "))
            sources[row['source']].append(row)
        elif line.startswith("AMSPACE_COUNTS "):
            counts.append(json.loads(line.removeprefix("AMSPACE_COUNTS ")))
    if not counts and not sources:
        raise ValueError(f"{path}: no trace records; set AMSPACE_TRACE_TILING=1 in the measured process")
    result = {}
    for source, rows in sources.items():
        bucket = result[source] = {"received": len(rows)}
        for r in rows:
            effects = [r[k] for k in ('preview_ns', 'first_ax_ns', 'native_request_ns') if k in r]
            if effects:
                r['first_effect_ns'] = min(effects)
        for start, end in [('origin','received'), ('origin','preview'), ('origin','first_effect'),
                           ('origin','observed'), ('origin','all_confirmed'),
                           ('received','delivered'), ('received','preview'), ('received','first_ax'),
                           ('received','first_effect'), ('received','observed'), ('received','confirmed'),
                           ('preview','all_confirmed'), ('received','all_confirmed'),
                           ('received','eligible'), ('eligible','first_ax')]:
            a, b = start + '_ns', end + '_ns'
            values = [(r[b] - r[a]) / 1e6 for r in rows if a in r and b in r and r[b] >= r[a]]
            if values:
                bucket[start + '_to_' + end] = {"n": len(values), "missing": len(rows)-len(values), **percentiles(values)}
        for reason in ('no_change', 'rejected', 'superseded', 'dropped'):
            bucket[reason] = sum(reason + '_ns' in r for r in rows)
    return {'sources': result, 'counter_snapshots': counts, 'authority': 'program stages, not presented pixels'}


# One-sided 95% Student critical values rounded up. For n>31, df=30 is
# conservative; sessions, not individual gestures, are independent replicas.
T = (0, 6.314, 2.920, 2.354, 2.132, 2.016, 1.944, 1.895, 1.860, 1.834,
     1.813, 1.796, 1.783, 1.771, 1.762, 1.754, 1.746, 1.740, 1.735, 1.730,
     1.725, 1.721, 1.718, 1.715, 1.711, 1.709, 1.706, 1.704, 1.702, 1.700, 1.698)


def upper(deltas, noise):
    mean = statistics.mean(deltas)
    h = T[min(len(deltas)-1,30)] * statistics.stdev(deltas) / math.sqrt(len(deltas))
    return (abs(mean) if noise else mean) + h


def load_pairs(paths):
    return [(json.loads(Path(a).read_text()), json.loads(Path(b).read_text())) for a,b in paths]


def comparison(aa, ab, mode):
    if mode == 'idle':
        metrics = {'cpu_percent_one_core': 0.10, 'interrupt_wakeups_per_s': 0.2,
                   'package_idle_wakeups_per_s': 0.2, 'rss_mib_median': 2.0}
    else:
        # Whole scenario process set: AMSpace + WindowServer + fixture(s).
        # An AMSpace-only reading deliberately has no such key.
        metrics = {'cpu_seconds_all_processes_per_gesture': 5.0}
    result = {}
    for metric, margin in metrics.items():
        both = []
        for pairs in (aa,ab):
            deltas = []
            for left,right in pairs:
                if mode == 'idle' and min(left['seconds'],right['seconds']) < 120:
                    continue
                if mode == 'gesture' and min(left.get('gestures',0),right.get('gestures',0)) < 200:
                    continue
                if metric not in left or metric not in right:
                    continue
                a,b = left[metric],right[metric]
                if not all(isinstance(x,(float,int)) and math.isfinite(x) for x in (a,b)):
                    continue
                if mode == 'gesture' and a <= 0:
                    continue
                deltas.append(b-a if mode == 'idle' else 100*(b/a-1))
            both.append(deltas)
        control, test = both
        row = result[metric] = {'aa_pairs':len(control), 'ab_pairs':len(test), 'margin':margin}
        if min(len(control),len(test)) < 5:
            row['verdict'] = 'inconclusive: fewer than five qualified pairs'
            continue
        noise, observed = upper(control,True), upper(test,False)
        row.update(aa_upper95=round(noise,5),ab_upper95=round(observed,5),
                   verdict='inconclusive: control noise' if noise>margin else
                           'not demonstrated' if observed>margin else 'within margin')
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command',required=True)
    sub.add_parser('trace',help='summarize one process stderr without imputing missing stages').add_argument('log')
    pairs = sub.add_parser('pairs',help='compare comparable alternating sessions; order each pair as reference, candidate')
    pairs.add_argument('--aa',action='append',nargs=2,required=True,metavar=('A1','A2'))
    pairs.add_argument('--ab',action='append',nargs=2,required=True,metavar=('A','B'))
    pairs.add_argument('--mode',choices=('idle','gesture'),default='idle')
    args = parser.parse_args()
    try:
        result = trace_summary(args.log) if args.command == 'trace' else comparison(load_pairs(args.aa),load_pairs(args.ab),args.mode)
    except (ValueError, OSError, KeyError) as error:
        parser.exit(1, f'{error}\n')
    print(json.dumps(result,indent=2,allow_nan=False))


if __name__ == '__main__':
    main()
