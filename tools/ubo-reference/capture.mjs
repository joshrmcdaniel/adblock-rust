// Run through reference.py with a freshly verified source tree, never a system extension.
import { readFileSync } from 'node:fs';
import { register } from 'node:module';
import { pathToFileURL, domainToASCII } from 'node:url';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';

const [source, suffixes, fixtures, pin] = process.argv.slice(2);
const profile = JSON.parse(readFileSync(new URL('./profile.json', import.meta.url)));
const load = file => import(pathToFileURL(source + '/src/js/' + file + '.js'));
const hash = text => createHash('sha256').update(text).digest('hex');
register('./external.mjs', import.meta.url);
globalThis.self = globalThis;
globalThis.vAPI = {
    getURL: path => 'moz-extension://local' + path,
    defer: { create: () => ({ on() {}, off() {} }) },
};
const psl = (await load('publicsuffix')).default;
psl.parse(readFileSync(suffixes, 'utf8'), domainToASCII);
assert.equal(psl.getDomain('a.b.co.uk'), 'b.co.uk');
const { AstFilterParser, utils } = await load('static-filtering-parser');
const { CompiledListWriter, CompiledListReader } = await load('static-filtering-io');
const { StaticNetFilteringEngine, FilterCompiler } = await load('static-net-filtering');
const { FilteringContext } = await load('filtering-context');
const { redirectEngine } = await load('redirect-engine');
const engine = new StaticNetFilteringEngine();
globalThis.background = {
    staticNetFilteringEngine: engine,
    normalizeTabURL: url => url,
    isTrustedSite: url => profile.trustedSites.includes(url),
    userSettings: { advancedUserEnabled: profile.advancedUserEnabled },
};
const { PageStore } = await load('pagestore');
const corpus = JSON.parse(readFileSync(fixtures));
const sourceMap = new Map();
function compile(lists) {
    engine.reset();
    sourceMap.clear();
    const rules = {};
    for (const id of lists) {
        const list = corpus.sources[id];
        assert.equal(list.grants, 0, "Only the locked no-grant profile is supported");
        const parser = new AstFilterParser({
            nativeCssHas: profile.nativeCssHas, trustedSource: false,
            trustedTokens: new Set(profile.trustedTokens), maxTokenLength: engine.MAX_TOKEN_LENGTH,
        });
        const writer = new CompiledListWriter();
        const compiler = new FilterCompiler();
        writer.properties.set('name', id);
        for (const [index, raw] of list.rules.entries()) {
            const key = id + ':' + (index + 1);
            sourceMap.set(raw, key);
            parser.parse(raw);
            const parsed = parser.isNetworkFilter() ? (parser.isUnsupported() ? 'unsupported' : parser.hasError() ? 'rejected' : 'network') : 'ignored';
            const compiled = parser.isNetworkFilter() && compiler.compile(parser, writer);
            rules[key] = {parsed, compiled, error: compiler.error ?? null};
        }
        engine.fromCompiled(new CompiledListReader(writer.toString()));
    }
    engine.freeze();
    engine.optimize();
    return rules;
}
function log(entry) {
    if (!entry) return null;
    return { id: sourceMap.get(entry.raw) ?? null, raw: entry.raw ?? null,
        result: entry.result ?? null, source: entry.source ?? null, modifier: entry.modifier === true };
}
function context(request) {
    const c = new FilteringContext().fromDetails({
        originURL: request.source, type: request.type, url: request.url,
    });
    c.setTabOriginFromURL(request.top ?? request.source);
    c.setMethod(request.method ?? '');
    if (request.method) assert.ok(c.method !== 0);
    return c;
}
function capture(test) {
    const { request, lists } = test;
    assert.equal(Buffer.byteLength(request.url), request.length);
    redirectEngine.resources.clear();
    redirectEngine.aliases.clear();
    for (const res of profile.resources) {
        if (!request.resources.includes(res.name)) continue;
        assert.equal(res.permission, 0);
        redirectEngine.resourcesFromString(res.name + ' ' + res.mime + '\n/// alias ' + res.alias + '\n' + res.body);
        assert.ok(redirectEngine.hasToken(res.alias));
    }
    const rules = compile(lists);
    globalThis.topURL = request.top ?? request.source;
    const c = context(request);
    const result = engine.matchRequest(c);
    const matched = result ? log(engine.toLogData()) : null;
    const important = result === 1 && engine.isBlockImportant();
    const page = PageStore.factory(1, {});
    const p = context(request);
    const actual = page.filterRequest(p);
    const events = [p.filter].flat().filter(Boolean).map(log);
    const target = p.redirectURL ?? null;
    let headers = null;
    if (actual !== 1 && request.response_headers !== null && request.request_headers !== null) {
        headers = page.filterOnHeaders(p, request.response_headers, request.request_headers);
    }
    const headerRule = headers ? log(p.filter) : null;
    const decision = {
        blocked: actual === 1, exception: actual === 2, important,
        rule: matched?.id ?? null, rewrite: actual === 1 ? null : target,
        redirect: actual === 1 ? target : null, headers,
        directives: null,
        actions: events.filter(e => e.modifier),
        execution: null, budget: null,
    };
    return {id: test.id, pin, profile: profile.name, input: hash(JSON.stringify(test, (_, value) =>
            value && !Array.isArray(value) && typeof value === 'object'
                ? Object.fromEntries(Object.keys(value).sort().map(key => [key, value[key]]))
                : value)),
        lists, rules, method: request.method, method_bit: c.method, static: {result, matched},
        page: {result: actual, events, headerRule}, layers: ['static','page',...(actual === 1 ? ['redirect'] : []),...(headers===null?[]:['headers'])],
        decision};
}
const observations = [capture(corpus.cases[Number(process.argv[6])])];
// Measure the preprocessing pass separately, after evaluating the active lists.
const preprocessed = utils.preparser.prune(corpus.preprocess.input, profile.environments);
assert.equal(preprocessed.split('\n').filter(line => line && !line.startsWith('!')).join('\n'), corpus.preprocess.active);
for (const row of observations) console.log(JSON.stringify({...row, preprocessed:preprocessed.trim()}));
