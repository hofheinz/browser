// Generates core/testdata/ubo_rules.json by running uBlock Origin's own rule engines on random
// rules and requests. The Rust core is tested against the result.
//
//   git clone --depth 1 --branch 1.78.2 https://github.com/gorhill/uBlock ubo
//   curl -o psl.dat https://raw.githubusercontent.com/publicsuffix/list/master/public_suffix_list.dat
//   node tools/dev/gen_ubo_vectors.mjs ubo psl.dat > core/testdata/ubo_rules.json

import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const [ubo, pslFile] = process.argv.slice(2);
const load = p => import(pathToFileURL(resolve(ubo, 'src/js', p)));

const psl = (await load('publicsuffix.js')).default ?? await load('publicsuffix.js');
const punycode = (await import(pathToFileURL(resolve(ubo, 'src/lib/punycode.js')))).default;
psl.parse(readFileSync(pslFile, 'utf8'), punycode.toASCII);

const Hosts = (await load('dynamic-net-filtering.js')).default;
const Urls = (await load('url-net-filtering.js')).default;
const Switches = (await load('hnswitches.js')).default;

// Small deterministic generator, so that the file only changes when uBO's behaviour does.
let seed = 12345;
const rnd = n => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return (seed >>> 8) % n; };
const pick = a => a[rnd(a.length)];

const hosts = ['example.com', 'www.example.com', 'a.www.example.com', 'notexample.com', 'cdn.net',
    'img.cdn.net', 'x.co.uk', 'y.co.uk', 'www.x.co.uk', 'localhost', '10.0.0.1', '10.0.0.2',
    'a.github.io', 'b.github.io', 'net', 'com'];
const scopes = [...hosts, ...Array(24).fill('*')];
const ruleTypes = ['*', 'inline-script', '1p-script', '3p-script', '3p-frame', 'image', '3p'];
const actions = ['block', 'allow', 'noop'];
const requestTypes = ['script', 'inline-script', 'sub_frame', 'object', 'image', 'stylesheet',
    'font', 'media', 'xmlhttprequest', 'websocket', 'other'];
const urlTypes = ['*', '*', 'script', 'image', 'xmlhttprequest', 'sub_frame'];
const paths = ['', 'ads/', 'ads/a.js', 'ok/', 'x?y=1'];
const names = ['no-scripting', 'no-popups', 'no-cosmetic-filtering', 'no-remote-fonts'];
const result = [null, ...actions];

const cases = [];
for ( let i = 0; i < 300; i++ ) {
    const rules = [];
    const n = 2 + rnd(9);
    for ( let j = 0; j < n; j++ ) {
        const dst = pick(scopes);
        rules.push(`${pick(scopes)} ${dst} ${dst === '*' ? pick(ruleTypes) : '*'} ${pick(actions)}`);
    }
    const urlRules = [];
    for ( let j = rnd(8); j > 0; j-- ) {
        urlRules.push(`${pick(scopes)} https://${pick(['cdn.net', 'img.cdn.net'])}/${pick(paths)} ${pick(urlTypes)} ${pick(actions)}`);
    }
    const switches = [];
    for ( let j = rnd(5); j > 0; j-- ) {
        switches.push(`${pick(names)}: ${pick(scopes)} ${pick(['true', 'false'])}`);
    }
    const h = new Hosts(); h.fromString(rules.join('\n'));
    const u = new Urls(); u.fromString(urlRules.join('\n'));
    const s = new Switches(); s.fromString(switches.join('\n'));

    const requests = [];
    for ( let j = 0; j < 12; j++ ) {
        const src = pick(hosts), dst = pick(hosts), type = pick(requestTypes);
        requests.push([src, dst, type, result[h.evaluateCellZY(src, dst, type)]]);
    }
    const urls = [];
    if ( urlRules.length !== 0 ) {
        for ( let j = 0; j < 6; j++ ) {
            const src = pick(hosts), type = pick(requestTypes);
            const url = `https://${pick(['cdn.net', 'img.cdn.net'])}/${pick(paths)}`;
            urls.push([src, url, type, result[u.evaluateZ(src, url, type)]]);
        }
    }
    const flags = [];
    if ( switches.length !== 0 ) {
        for ( let j = 0; j < 6; j++ ) {
            const name = pick(names), host = pick(hosts);
            const on = s.evaluateZ(name, host);
            flags.push([name, host, s.r === 0 ? null : on]);
        }
    }
    cases.push({ rules, urlRules, switches, requests, urls, flags });
}
process.stdout.write('[\n' + cases.map(c => JSON.stringify(c)).join(',\n') + '\n]\n');
