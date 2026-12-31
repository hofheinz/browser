// Collects uBlock Origin's scriptlets and redirect resources into one file for the filter engine.
//
//   git clone --depth 1 --branch 1.78.2 https://github.com/gorhill/uBlock ubo
//   node tools/dev/gen_resources.mjs ubo > core/browser-core/resources/ubo.json
//
// Output: JSON array of adblock-rust "Resource" objects.

import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const ubo = resolve(process.argv[2]);
const load = p => import(pathToFileURL(resolve(ubo, 'src/js', p)));
const { builtinScriptlets } = await load('resources/scriptlets.js');
const redirects = (await load('redirect-resources.js')).default;

const base64 = data => Buffer.from(data).toString('base64');
const list = x => x === undefined ? [] : Array.isArray(x) ? x : [ x ];
const resources = [];
const taken = new Map();

const add = r => {
    r.aliases = r.aliases.filter(a => {
        if ( taken.has(a) === false ) { return true; }
        console.error(`alias ${a} of ${r.name} is already used by ${taken.get(a)}`);
    });
    if ( taken.has(r.name) ) { throw new Error(`duplicate name ${r.name}`); }
    for ( const n of [ r.name, ...r.aliases ] ) { taken.set(n, r.name); }
    resources.push(r);
};

const REQUIRES_TRUST = 1;

for ( const s of builtinScriptlets ) {
    const helper = s.name.endsWith('.fn');
    const code = s.fn.toString();
    // The engine calls scriptlets by name, helpers only have to be declarations.
    const declaration = helper ? /^((async\s+)?function\b|class\s)/ : /^function\s+[^(){}\s]+\s*\(/;
    if ( declaration.test(code) === false ) {
        throw new Error(`${s.name}: unexpected code ${code.slice(0, 60)}`);
    }
    add({
        name: s.name,
        aliases: list(s.aliases),
        kind: { mime: helper ? 'fn/javascript' : 'application/javascript' },
        content: base64(code),
        dependencies: list(s.dependencies),
        ...(s.requiresTrust ? { permission: REQUIRES_TRUST } : {}),
    });
}

const mimes = {
    css: 'text/css', gif: 'image/gif', html: 'text/html', js: 'application/javascript',
    json: 'application/json', mp3: 'audio/mp3', mp4: 'video/mp4', png: 'image/png',
    txt: 'text/plain', xml: 'text/xml',
};
// Need parts of the extension that do not exist here.
const unusable = new Set([ 'click2load.html' ]);

for ( const [ name, details ] of redirects ) {
    if ( unusable.has(name) ) { continue; }
    const mime = mimes[name.split('.').pop()] ?? 'text/plain';
    let data = readFileSync(resolve(ubo, 'src/web_accessible_resources', name));
    if ( taken.has(name) ) {
        console.error(`redirect ${name} is also a scriptlet of ${taken.get(name)}`);
        continue;
    }
    add({ name, aliases: list(details.alias), kind: { mime }, content: base64(data) });
}

for ( const r of resources ) {
    for ( const d of r.dependencies ?? [] ) {
        if ( taken.get(d) !== d ) { throw new Error(`${r.name} needs unknown ${d}`); }
    }
}

process.stdout.write('[\n' + resources.map(r => JSON.stringify(r)).join(',\n') + '\n]\n');
console.error(`${resources.length} resources, ${builtinScriptlets.length} of them scriptlets`);
