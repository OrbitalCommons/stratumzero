"""Deterministic checks for the reference-fixture schematic: netlist vs expect.py, ERC."""
import json, os, subprocess, sys, tempfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sexp import parse, unq, find, find1
from expect import NETS, NC


def netlist(sch):
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, 'out.net')
        subprocess.run(['kicad-cli', 'sch', 'export', 'netlist', '-o', out, sch], check=True, capture_output=True)
        t = parse(open(out).read())[0]
    nets = {}
    for n in find(find1(t, 'nets'), 'net'):
        name = unq(find1(n, 'name')[1])
        nets[name] = sorted((unq(find1(nd, 'ref')[1]), unq(find1(nd, 'pin')[1])) for nd in find(n, 'node'))
    comps = {}
    for c in find(find1(t, 'components'), 'comp'):
        fp = find1(c, 'footprint')
        comps[unq(find1(c, 'ref')[1])] = dict(value=unq(find1(c, 'value')[1]), fp=unq(fp[1]) if fp else '')
    return nets, comps


def check_netlist(sch):
    """Every intended net must exist exactly (no missing or extra pins); no other multi-pin nets."""
    nets, comps = netlist(sch)
    pin2net = {p: n for n, ps in nets.items() for p in ps}
    errs, used = [], set()
    for name, pins in NETS.items():
        ns = {pin2net.get(p) for p in pins}
        if None in ns:
            errs.append(f'{name}: pins missing from netlist {[p for p in pins if p not in pin2net]}')
        ns.discard(None)
        if len(ns) != 1:
            errs.append(f'{name}: split across {sorted(ns)}'); continue
        n = ns.pop(); used.add(n)
        extra = set(nets[n]) - set(pins)
        if extra:
            errs.append(f'{name} ({n}): unexpected members {sorted(extra)}')
    for p in NC:
        n = pin2net.get(p)
        if n and len(nets[n]) > 1:
            errs.append(f'NC pin {p} is on net {n} with {nets[n]}')
    for n, ps in nets.items():
        if n not in used and len(ps) > 1:
            errs.append(f'unintended net {n}: {ps}')
    return errs, nets, comps


def run_erc(sch):
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, 'erc.json')
        subprocess.run(['kicad-cli', 'sch', 'erc', '--format', 'json', '-o', out, sch], capture_output=True)
        data = json.load(open(out))
    return [f"{v['type']}: " + '; '.join(i['description'] for i in v['items'])
            for sheet in data['sheets'] for v in sheet['violations']]


if __name__ == '__main__':
    sch = sys.argv[1]
    errs, nets, comps = check_netlist(sch)
    print(f'{len(nets)} nets, {len(comps)} components, {len(errs)} netlist problems')
    for e in errs: print(' -', e)
    erc = run_erc(sch)
    print(f'ERC: {len(erc)} violations')
    for e in erc: print(' -', e)
