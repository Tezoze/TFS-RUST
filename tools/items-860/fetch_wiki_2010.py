"""Save the TibiaWiki item pages as they were during 8.60.

For every item name in data/items/860/items.ron that is pickupable or equipment, find its
TibiaWiki page and save the last revision before the cutoff (8.61 came out on
2010-08-23, so the default cutoff is the end of the 8.60 period).

Usage: fetch_wiki_2010.py OUT_DIR [--cutoff 2010-08-23T00:00:00Z] [--repo DIR]

OUT_DIR gets names.json, resolved.json (name -> page title), pages/<title>.json
({title, timestamp, revid, text}) and now.json (title -> today's text, used to spot 2010
values that were later corrected). Reruns skip pages already saved.
"""
import json, os, sys, time, urllib.request, urllib.parse
import argparse
import re
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument('out')
ap.add_argument('--cutoff', default='2010-08-23T00:00:00Z')
ap.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[2])
args = ap.parse_args()
out, cutoff = args.out, args.cutoff
os.makedirs(out, exist_ok=True)
names = set()
for row in re.split(r'\n        (?=Item\()', (args.repo / 'data/items/860/items.ron').read_text())[1:]:
    n = re.search(r'name: "((?:[^"\\]|\\.)*)"', row).group(1)
    if n and ('Pickupable' in row or any(k in row for k in ('weapon_type:', 'slot_type:', 'armor:', 'attack:'))):
        names.add(n)
names = sorted(names)
json.dump(names, open(os.path.join(out, 'names.json'), 'w'))
API = 'https://tibia.fandom.com/api.php?'
SMALL = {'of', 'the', 'a', 'an', 'and', 'in', 'on', 'to', 'with', 'for', 'from', 'at', 'de'}
def get(params):
    for attempt in range(5):
        try:
            req = urllib.request.Request(API + urllib.parse.urlencode(params), headers={'User-Agent': 'Mozilla/5.0'})
            return json.load(urllib.request.urlopen(req, timeout=60))
        except Exception as e:
            print('retry', attempt, e, flush=True); time.sleep(5 * (attempt + 1))
    raise SystemExit('gave up')
def variants(n):
    w = n.split(' ')
    a = ' '.join(x[:1].upper() + x[1:] for x in w)
    b = ' '.join((x if i and x in SMALL else x[:1].upper() + x[1:]) for i, x in enumerate(w))
    return list(dict.fromkeys([b, a, n[:1].upper() + n[1:]]))
resolved_path = os.path.join(out, 'resolved.json')
if os.path.exists(resolved_path):
    resolved = json.load(open(resolved_path))
else:
    cand = {n: variants(n) for n in names}
    alltitles = sorted({v for vs in cand.values() for v in vs})
    found = {}
    for i in range(0, len(alltitles), 50):
        d = get({'action': 'query', 'titles': '|'.join(alltitles[i:i + 50]), 'redirects': '1', 'format': 'json'})
        q = d.get('query', {})
        norm = {x['from']: x['to'] for x in q.get('normalized', [])}
        red = {x['from']: x['to'] for x in q.get('redirects', [])}
        ok = {p['title'] for p in q.get('pages', {}).values() if 'missing' not in p and 'invalid' not in p}
        for t in alltitles[i:i + 50]:
            t2 = norm.get(t, t); t3 = red.get(t2, t2)
            if t3 in ok: found[t] = t3
        time.sleep(0.5)
    resolved = {n: next((found[v] for v in cand[n] if v in found), None) for n in names}
    json.dump(resolved, open(resolved_path, 'w'), indent=0)
print('resolved', sum(1 for v in resolved.values() if v), 'of', len(resolved), flush=True)
pages_dir = os.path.join(out, 'pages'); os.makedirs(pages_dir, exist_ok=True)
for title in sorted({v for v in resolved.values() if v}):
    f = os.path.join(pages_dir, title.replace('/', '_') + '.json')
    if os.path.exists(f):
        continue
    d = get({'action': 'query', 'titles': title, 'prop': 'revisions', 'rvprop': 'content|timestamp|ids',
             'rvslots': 'main', 'rvlimit': '1', 'rvstart': cutoff, 'rvdir': 'older', 'format': 'json'})
    rec = {'title': title, 'timestamp': None, 'text': None}
    for pg in d.get('query', {}).get('pages', {}).values():
        r = (pg.get('revisions') or [None])[0]
        if r:
            rec = {'title': title, 'timestamp': r['timestamp'], 'revid': r.get('revid'),
                   'text': r.get('slots', {}).get('main', {}).get('*') or r.get('*')}
    json.dump(rec, open(f, 'w'))
    time.sleep(0.4)
now_path = os.path.join(out, 'now.json')
now = json.load(open(now_path)) if os.path.exists(now_path) else {}
titles = sorted({v for v in resolved.values() if v} - set(now))
for i in range(0, len(titles), 50):
    d = get({'action': 'query', 'titles': '|'.join(titles[i:i + 50]), 'prop': 'revisions',
             'rvprop': 'content', 'rvslots': 'main', 'format': 'json'})
    for pg in d.get('query', {}).get('pages', {}).values():
        r = (pg.get('revisions') or [None])[0]
        if r:
            now[pg['title']] = r.get('slots', {}).get('main', {}).get('*') or r.get('*')
    json.dump(now, open(now_path, 'w'))
    time.sleep(0.5)
print('done', len(os.listdir(pages_dir)), 'now', len(now), flush=True)
