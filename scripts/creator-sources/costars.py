#!/usr/bin/env python3
"""Co-star graph from StashDB scene credits (D77).

The directory already links 28,773 members to `stashdb.org/performers/<uuid>` (the crawl wrote
that link). That uuid is the only thing needed: `queryScenes(performers:{value:[...ids],
modifier:INCLUDES})` answers, per page, every scene those performers appear in with its studio
and its performers. Two members who appear in the same scene worked together; the count is the
edge weight.

    ./costars.py scenes --workers 6        # fetch, resumable per batch, ~10 min for all 28,773
    ./costars.py edges                     # scenes/*.jsonl -> costars.csv (handle_a,handle_b,scenes,studios)
    ./costars.py stats                     # what has been fetched so far

State lives in ~/.local/state/orbital-costars/ (batches.jsonl not used; scenes/<batch>.jsonl is
the state — an existing file is a finished batch). Nothing here writes to the database.
"""
import argparse
import json
import os
import random
import subprocess
import sys
import threading
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor

ENDPOINT = 'https://stashdb.org/graphql'
KEY_FILE = os.path.expanduser('~/.config/orbital-creators.env')
DB_ENV = os.path.expanduser('~/.config/systemd/user/orbital-db.env')
STATE = os.path.expanduser('~/.local/state/orbital-costars')
BATCH = 40
PER_PAGE = 100
UA = 'Mozilla/5.0 (X11; Linux x86_64) orbital-costars/1.0'

QUERY = ('query { queryScenes(input:{performers:{value:%s,modifier:INCLUDES},per_page:%d,page:%d})'
         ' { count scenes { id studio { id name } performers { performer { id } } } } }')


def env_file(path):
    out = {}
    with open(path) as f:
        for line in f:
            line = line.strip()
            if '=' in line and not line.startswith('#'):
                k, v = line.split('=', 1)
                out[k.strip()] = v.strip().strip('"').strip("'")
    return out


def api_key():
    return env_file(KEY_FILE)['STASHDB_KEY']


def db_url():
    return env_file(DB_ENV)['DATABASE_URL']


def psql(sql):
    r = subprocess.run(['psql', db_url(), '-At', '-F', '\t', '-c', sql],
                       capture_output=True, text=True, timeout=300)
    if r.returncode != 0:
        raise SystemExit(f'psql failed: {r.stderr.strip()[:300]}')
    return [line.split('\t') for line in r.stdout.splitlines() if line]


def performers():
    """(performer uuid, member handle) for every visible member with a StashDB performer link."""
    rows = psql("SELECT substring(l.url from 'performers/([0-9a-f-]+)'), u.handle "
                "  FROM links l JOIN users u ON u.id = l.user_id "
                " WHERE u.hidden = false AND l.url ILIKE '%stashdb.org/performers/%' "
                " GROUP BY 1, 2 ORDER BY 2")
    return [(r[0], r[1]) for r in rows if len(r) == 2 and r[0]]


_lock = threading.Lock()
_done = 0
_started = time.time()


def gql(query, key, attempts=5):
    body = json.dumps({'query': query}).encode()
    for attempt in range(attempts):
        try:
            req = urllib.request.Request(ENDPOINT, data=body, headers={
                'ApiKey': key, 'Content-Type': 'application/json', 'User-Agent': UA})
            with urllib.request.urlopen(req, timeout=90) as resp:
                d = json.loads(resp.read())
            if 'errors' in d:
                raise RuntimeError(str(d['errors'])[:200])
            return d['data']
        except Exception as e:  # noqa: BLE001 — retry everything once with backoff
            if attempt == attempts - 1:
                raise
            time.sleep(1.5 * (attempt + 1) + random.random())
    raise RuntimeError('unreachable')


def fetch_batch(ids, key, out_dir):
    """One batch: every scene those ids appear in. Writes scenes/<first id>.jsonl when complete."""
    path = os.path.join(out_dir, ids[0] + '.jsonl')
    if os.path.exists(path):
        with _lock:
            globals()['_skipped'] = globals().get('_skipped', 0) + 1
        return 0
    scenes = []
    total = None
    page = 1
    ids_json = json.dumps(ids)
    while True:
        d = gql(QUERY % (ids_json, PER_PAGE, page), key)['queryScenes']
        if total is None:
            total = d['count']
        rows = d['scenes'] or []
        scenes.extend(rows)
        if not rows or len(scenes) >= total or page >= 60:
            break
        page += 1
    tmp = path + '.tmp'
    with open(tmp, 'w') as f:
        for s in scenes:
            f.write(json.dumps({'id': s['id'], 'studio': s.get('studio') or {},
                                'performers': [p['performer']['id'] for p in (s.get('performers') or [])]}) + '\n')
    os.rename(tmp, path)
    with _lock:
        globals()['_done'] = globals().get('_done', 0) + 1
        if globals()['_done'] % 20 == 0:
            el = time.time() - _started
            print(f'  batch {globals()["_done"]} done, {globals().get("_skipped", 0)} already present, {el:.0f}s', flush=True)
    return len(scenes)


def cmd_scenes(args):
    out_dir = os.path.join(STATE, 'scenes')
    os.makedirs(out_dir, exist_ok=True)
    people = performers()
    if args.limit:
        people = people[:args.limit]
    batches = [people[i:i + BATCH] for i in range(0, len(people), BATCH)]
    missing = [b for b in batches if not os.path.exists(os.path.join(out_dir, b[0][0] + '.jsonl'))]
    print(f'{len(people)} performers, {len(batches)} batches of {BATCH}, {len(missing)} to fetch', flush=True)
    key = api_key()
    scenes = 0
    with ThreadPoolExecutor(max_workers=args.workers) as ex:
        for n in ex.map(lambda b: fetch_batch([p[0] for p in b], key, out_dir), missing):
            scenes += n
    print(f'fetched {scenes} scenes in {time.time() - _started:.0f}s', flush=True)


def cmd_edges(args):
    out_dir = os.path.join(STATE, 'scenes')
    people = performers()
    id_to_handle = {pid: h for pid, h in people}
    pairs = {}
    studios = {}
    scenes = 0
    for name in sorted(os.listdir(out_dir)):
        if not name.endswith('.jsonl'):
            continue
        with open(os.path.join(out_dir, name)) as f:
            for line in f:
                s = json.loads(line)
                scenes += 1
                ours = sorted({id_to_handle[p] for p in s['performers'] if p in id_to_handle})
                for i in range(len(ours)):
                    for j in range(i + 1, len(ours)):
                        k = (ours[i], ours[j])
                        pairs[k] = pairs.get(k, 0) + 1
                        sid = s['studio'].get('id')
                        if sid:
                            studios.setdefault(k, set()).add(sid)
    path = os.path.join(STATE, 'costars.csv')
    with open(path, 'w') as f:
        for (a, b), n in sorted(pairs.items(), key=lambda kv: -kv[1]):
            f.write(f'{a},{b},{n},{len(studios.get((a, b), ()))}\n')
    print(f'{scenes} scenes read, {len(pairs)} pairs -> {path}', flush=True)


def cmd_stats(args):
    out_dir = os.path.join(STATE, 'scenes')
    files = [n for n in os.listdir(out_dir) if n.endswith('.jsonl')] if os.path.isdir(out_dir) else []
    scenes = 0
    for name in files:
        with open(os.path.join(out_dir, name)) as f:
            scenes += sum(1 for _ in f)
    people = performers()
    print(f'{len(files)} batches fetched ({len(files) * BATCH} of {len(people)} performers), {scenes} scenes')


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    s = sub.add_parser('scenes')
    s.add_argument('--workers', type=int, default=6)
    s.add_argument('--limit', type=int, default=0, help='only the first N performers (debug)')
    s.set_defaults(fn=cmd_scenes)
    e = sub.add_parser('edges')
    e.set_defaults(fn=cmd_edges)
    st = sub.add_parser('stats')
    st.set_defaults(fn=cmd_stats)
    args = ap.parse_args()
    args.fn(args)


if __name__ == '__main__':
    main()
