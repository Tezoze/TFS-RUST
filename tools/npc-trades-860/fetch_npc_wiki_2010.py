"""Save the TibiaWiki NPC pages (and the pages their trade lists link to) as they were
during 8.60.

For every NPC in data/npc/scripts (the `NpcType("...")` name), save the last revision of
its TibiaWiki page before the cutoff (8.61 came out on 2010-08-23). Then, for every page
linked from a `buys =` / `sells =` field of those pages, save its last revision before the
cutoff too (rune pages carry the 8.6 per-rune price and rune words, item pages the
canonical name).

Usage: fetch_npc_wiki_2010.py OUT_DIR [--cutoff 2010-08-23T00:00:00Z] [--repo DIR]

OUT_DIR gets npcs.json (script stem -> NPC name), npc/<title>.json and
linked/<title>.json, each {title, requested, timestamp, revid, text}. Keep OUT_DIR out of
the repository. Reruns skip pages already saved.
"""
import argparse
import json
import os
import re
import time
import urllib.parse
import urllib.request
from pathlib import Path

API = 'https://tibia.fandom.com/api.php?'


def get(params):
    for attempt in range(5):
        try:
            req = urllib.request.Request(API + urllib.parse.urlencode(params),
                                         headers={'User-Agent': 'Mozilla/5.0'})
            return json.load(urllib.request.urlopen(req, timeout=60))
        except Exception as e:  # network hiccups: back off and retry
            print('retry', attempt, e, flush=True)
            time.sleep(5 * (attempt + 1))
    raise SystemExit('gave up')


def fname(title):
    return title.replace('/', '_') + '.json'


def fetch_dated(title, cutoff):
    """Last revision of `title` (following redirects) before `cutoff`."""
    d = get({'action': 'query', 'titles': title, 'prop': 'revisions',
             'rvprop': 'content|timestamp|ids', 'rvslots': 'main', 'rvlimit': '1',
             'rvstart': cutoff, 'rvdir': 'older', 'redirects': '1', 'format': 'json'})
    rec = {'title': title, 'requested': title, 'timestamp': None, 'revid': None, 'text': None}
    for pg in d.get('query', {}).get('pages', {}).values():
        r = (pg.get('revisions') or [None])[0]
        if r:
            rec = {'title': pg['title'], 'requested': title, 'timestamp': r['timestamp'],
                   'revid': r.get('revid'),
                   'text': r.get('slots', {}).get('main', {}).get('*') or r.get('*')}
    return rec


# NPC names whose page has another title on TibiaWiki.
ALIASES = {"Nah'bob": "Nah'Bob"}


def fetch_all(titles, folder, cutoff, npc=False):
    os.makedirs(folder, exist_ok=True)
    for title in titles:
        f = os.path.join(folder, fname(title))
        if os.path.exists(f):
            continue
        rec = fetch_dated(ALIASES.get(title, title), cutoff)
        # A 2010 redirect page: follow it once by hand (the API follows today's redirects).
        m = rec['text'] and re.match(r'\s*#REDIRECT\s*\[\[([^\]|#]+)', rec['text'], re.I)
        if m:
            time.sleep(0.5)
            target = fetch_dated(m.group(1).strip(), cutoff)
            target['requested'] = title
            rec = target
        if npc and not re.search(r'\{\{\s*infobox[ _]npc', rec['text'] or '', re.I):
            # "Cobra" is the creature; the NPC page is "Cobra (NPC)".
            time.sleep(0.5)
            alt = fetch_dated(title + ' (NPC)', cutoff)
            if alt['text']:
                rec = alt
        rec['requested'] = title
        json.dump(rec, open(f, 'w'))
        print(title, '->', rec['title'], rec['timestamp'], flush=True)
        time.sleep(0.5)


LINK_SHOWN = re.compile(r'\[\[([^\]|#]+)(?:\|([^\]]*))?\]\]')


def trade_links(text):
    out = set()
    for field in ('buys', 'sells'):
        for m in re.finditer(r'\|\s*' + field + r'\s*=(.*?)(?=\n\s*\|\s*\w+\s*=|\|?\}\}|\Z)', text, re.S):
            for link, shown in LINK_SHOWN.findall(m.group(1)):
                link = link.strip()
                if link.lower() not in ('gp', 'gold', 'gold coin', 'gold coins') and ':' not in link:
                    out.add(link[:1].upper() + link[1:])
                    if 'rune' in (shown or link).lower() and 'rune' not in link.lower():
                        # "[[Antidote|Antidote rune]]": the spell page; the rune has its own
                        base = re.sub(r'\s*\([^)]*\)$', '', link)
                        base = base[:1].upper() + base[1:]
                        out |= {base + ' Rune', base + ' (Rune)', base + ' (rune)'}
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('out')
    ap.add_argument('--cutoff', default='2010-08-23T00:00:00Z')
    ap.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[2])
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    npcs = {}
    for path in sorted((args.repo / 'data/npc/scripts').rglob('*.lua')):
        m = re.search(r'NpcType\("([^"]+)"\)', path.read_text())
        if m:
            npcs[path.stem] = m.group(1)
    json.dump(npcs, open(os.path.join(args.out, 'npcs.json'), 'w'), indent=0)
    fetch_all(sorted(set(npcs.values())), os.path.join(args.out, 'npc'), args.cutoff, npc=True)
    links = set()
    npc_dir = os.path.join(args.out, 'npc')
    for f in os.listdir(npc_dir):
        rec = json.load(open(os.path.join(npc_dir, f)))
        if rec['text']:
            links |= trade_links(rec['text'])
    fetch_all(sorted(links), os.path.join(args.out, 'linked'), args.cutoff)
    print('done', len(npcs), 'npcs', len(links), 'linked pages', flush=True)


if __name__ == '__main__':
    main()
