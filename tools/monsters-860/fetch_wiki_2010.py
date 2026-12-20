"""Save the TibiaWiki creature pages as they were during 8.60.

For every creature in data/monster (its Lua `name`), find its TibiaWiki page and save the
last revision before the cutoff (8.61 came out on 2010-08-23, so the default cutoff is the
end of the 8.60 period), plus today's revision (used to spot 2010 values that were later
corrected). The pages stay outside the repository: pass a scratch folder.

Usage: fetch_wiki_2010.py OUT_DIR [--cutoff 2010-08-23T00:00:00Z] [--repo DIR]

OUT_DIR gets resolved.json (creature name -> page title or null), pages/<title>.json
({title, timestamp, revid, text}), pages_772/<title>.json (the same for the last revision
before 7.8, 2006-08-01: the page as it described the 7.72 creature) and now.json (title ->
today's text). Reruns skip pages already saved; delete resolved.json to resolve the titles
again.
"""
import argparse
import json
import os
import re
import time
import urllib.parse
import urllib.request
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument('out')
ap.add_argument('--cutoff', default='2010-08-23T00:00:00Z')
ap.add_argument('--cutoff-772', default='2006-08-01T00:00:00Z')
ap.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[2])
args = ap.parse_args()
out, cutoff = args.out, args.cutoff
os.makedirs(out, exist_ok=True)

# Creatures of data/monster that are not a TibiaWiki creature page under their own name.
# None: no 8.60 page (test or trap creatures, a copy of another race, or a page created
# after 8.60).
TITLE_OVERRIDES = {
    'monk': 'Monk (Creature)',
    'butterfly': None,           # 'Butterfly' (2010) lists blue, purple and red, and says a
    'yellow butterfly': None,    # yellow one "has not yet been seen in Tibia"
    'illusion': None,       # the demon illusion of the 7.72 Ferumbras fight, not a race
    'slime2': 'Slime',      # the slime that slimes and Thalas summon: one creature on the wiki
    'gamemaster': None,     # 'Gamemaster' is an article about the staff, 'Human' about the
    'human': None,          # race: no creature infobox
}

API = 'https://tibia.fandom.com/api.php?'


def get(params):
    for attempt in range(5):
        try:
            req = urllib.request.Request(API + urllib.parse.urlencode(params),
                                         headers={'User-Agent': 'Mozilla/5.0'})
            return json.load(urllib.request.urlopen(req, timeout=60))
        except Exception as e:  # noqa: BLE001 - network retry
            print('retry', attempt, e, flush=True)
            time.sleep(5 * (attempt + 1))
    raise SystemExit('gave up')


def monster_names(repo):
    names = []
    for f in sorted((repo / 'data/monster').rglob('*.lua')):
        m = re.search(r'^  name = "((?:[^"\\]|\\.)*)"', f.read_text(), re.M)
        if m:
            names.append(m.group(1))
    return names


SMALL = {'of', 'the', 'a', 'an', 'and', 'in', 'on', 'to', 'with', 'for', 'from', 'at', 'de'}


def variants(n):
    w = n.split(' ')
    a = ' '.join(x[:1].upper() + x[1:] for x in w)
    b = ' '.join((x if i and x in SMALL else x[:1].upper() + x[1:]) for i, x in enumerate(w))
    return list(dict.fromkeys([b, a, n[:1].upper() + n[1:]]))


names = monster_names(args.repo)
resolved_path = os.path.join(out, 'resolved.json')
if os.path.exists(resolved_path):
    resolved = json.load(open(resolved_path))
else:
    cand = {n: variants(n) for n in names if n.lower() not in TITLE_OVERRIDES}
    alltitles = sorted({v for vs in cand.values() for v in vs})
    found = {}
    for i in range(0, len(alltitles), 50):
        d = get({'action': 'query', 'titles': '|'.join(alltitles[i:i + 50]), 'redirects': '1',
                 'format': 'json'})
        q = d.get('query', {})
        norm = {x['from']: x['to'] for x in q.get('normalized', [])}
        red = {x['from']: x['to'] for x in q.get('redirects', [])}
        ok = {p['title'] for p in q.get('pages', {}).values()
              if 'missing' not in p and 'invalid' not in p}
        for t in alltitles[i:i + 50]:
            t2 = norm.get(t, t)
            t3 = red.get(t2, t2)
            if t3 in ok:
                found[t] = t3
        time.sleep(0.5)
    resolved = {}
    for n in names:
        if n.lower() in TITLE_OVERRIDES:
            resolved[n] = TITLE_OVERRIDES[n.lower()]
        else:
            resolved[n] = next((found[v] for v in cand[n] if v in found), None)
    json.dump(resolved, open(resolved_path, 'w'), indent=0)
print('resolved', sum(1 for v in resolved.values() if v), 'of', len(resolved), flush=True)

for sub, cut in (('pages', cutoff), ('pages_772', args.cutoff_772)):
    pages_dir = os.path.join(out, sub)
    os.makedirs(pages_dir, exist_ok=True)
    for title in sorted({v for v in resolved.values() if v}):
        f = os.path.join(pages_dir, title.replace('/', '_') + '.json')
        if os.path.exists(f):
            continue
        d = get({'action': 'query', 'titles': title, 'prop': 'revisions',
                 'rvprop': 'content|timestamp|ids', 'rvslots': 'main', 'rvlimit': '1',
                 'rvstart': cut, 'rvdir': 'older', 'format': 'json', 'redirects': '1'})
        rec = {'title': title, 'timestamp': None, 'text': None}
        for pg in d.get('query', {}).get('pages', {}).values():
            r = (pg.get('revisions') or [None])[0]
            if r:
                rec = {'title': title, 'timestamp': r['timestamp'], 'revid': r.get('revid'),
                       'text': r.get('slots', {}).get('main', {}).get('*') or r.get('*')}
        json.dump(rec, open(f, 'w'))
        time.sleep(0.5)
pages_dir = os.path.join(out, 'pages')

now_path = os.path.join(out, 'now.json')
now = json.load(open(now_path)) if os.path.exists(now_path) else {}
titles = sorted({v for v in resolved.values() if v} - set(now))
for i in range(0, len(titles), 50):
    d = get({'action': 'query', 'titles': '|'.join(titles[i:i + 50]), 'prop': 'revisions',
             'rvprop': 'content', 'rvslots': 'main', 'format': 'json', 'redirects': '1'})
    for pg in d.get('query', {}).get('pages', {}).values():
        r = (pg.get('revisions') or [None])[0]
        if r:
            now[pg['title']] = r.get('slots', {}).get('main', {}).get('*') or r.get('*')
    json.dump(now, open(now_path, 'w'))
    time.sleep(0.5)
print('done', len(os.listdir(pages_dir)), 'now', len(now), flush=True)
