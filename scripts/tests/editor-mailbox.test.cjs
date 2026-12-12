// SPDX-License-Identifier: Apache-2.0
const {test}=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs/promises'),os=require('node:os'),path=require('node:path'),crypto=require('node:crypto');
const {publishMailbox,readMailbox}=require('../editor-mailbox.cjs');
async function fixture(){const root=await fs.realpath(await fs.mkdtemp(path.join(os.tmpdir(),'airk-editor-mailbox-')));return {root,file:path.join(root,'reply.json')};}
async function cleanup(root){
    const temporary=await fs.realpath(os.tmpdir()),actual=await fs.realpath(root),info=await fs.lstat(root),relative=path.relative(temporary,actual);
    assert.equal(path.relative(root,actual),'');assert.equal(info.isSymbolicLink(),false);assert.equal(path.dirname(actual),temporary);
    assert.ok(relative&&!relative.startsWith('..')&&!path.isAbsolute(relative)&&/^airk-editor-mailbox-[A-Za-z0-9_-]+$/.test(path.basename(actual)));
    await fs.rm(actual,{recursive:true,force:true});
}

test('concurrent readers retain every immutable reply while new sequences publish', async () => {
    const {root} = await fixture();
    try {
        const files = Array.from({length: 24}, (_, i) => path.join(root, 'reply-' + i + '.json'));
        const data = {text: 'fictional '.repeat(2048)};
        await publishMailbox(files[0], {sequence: 0, data});
        const held = await fs.open(files[0], 'r');
        try {
            await Promise.all(files.slice(1).map(async (file, i) => {
                const expected = {sequence: i + 1, data};
                await publishMailbox(file, expected);
                assert.deepEqual(await readMailbox(file), expected);
                assert.deepEqual(await readMailbox(files[0]), {sequence: 0, data});
            }));
            assert.deepEqual(JSON.parse(await held.readFile('utf8')), {sequence: 0, data});
        } finally { await held.close(); }
        assert.deepEqual((await fs.readdir(root)).sort(), files.map(f => path.basename(f)).sort());
    } finally { await cleanup(root); }
});

test('missing alone is undefined; malformed JSON and oversized messages remain failures',async()=>{
    const {root,file}=await fixture();
    try{
        assert.equal(await readMailbox(file),undefined);
        await fs.writeFile(file,'{"incomplete":');await assert.rejects(readMailbox(file),SyntaxError);
        await fs.unlink(file);await publishMailbox(file,{preserved:true});const original=await fs.readFile(file);
        await assert.rejects(publishMailbox(file,{large:'x'.repeat(100)},{maxBytes:32}),/byte budget/);
        assert.deepEqual(await fs.readFile(file),original);assert.deepEqual(await fs.readdir(root),['reply.json']);
        await assert.rejects(readMailbox(file,{maxBytes:2}),/byte budget/);
        await assert.rejects(readMailbox('relative.json'),/Absolute/);
    }finally{await cleanup(root);}
});

test('exclusive stage collision and publication failure preserve foreign files',async()=>{
    const {root,file}=await fixture(),uuid='12345678-1234-4234-8234-123456789abc',stage=path.join(root,`.reply.json.${uuid}.stage`),random=crypto.randomUUID;
    try{
        await publishMailbox(file,{original:true});await fs.writeFile(stage,'foreign collision',{flag:'wx'});
        crypto.randomUUID=()=>uuid;
        await assert.rejects(publishMailbox(file,{replacement:true}),error=>error.code==='EEXIST');
        assert.equal(await fs.readFile(stage,'utf8'),'foreign collision');assert.deepEqual(await readMailbox(file),{original:true});
        crypto.randomUUID=random;
        const directory=path.join(root,'destination');await fs.mkdir(directory);await fs.writeFile(path.join(directory,'preserve'),'foreign marker');
        await assert.rejects(publishMailbox(directory,{mustNotReplaceDirectory:true}));
        assert.equal(await fs.readFile(path.join(directory,'preserve'),'utf8'),'foreign marker');
        assert.deepEqual((await fs.readdir(root)).sort(),[path.basename(stage),'destination','reply.json'].sort());
    }finally{crypto.randomUUID=random;await cleanup(root);}
});

test('two publishers of one sequence preserve the first complete publication', async () => {
    const {root, file} = await fixture();
    try {
        const results = await Promise.allSettled([1, 2].map(sequence => publishMailbox(file, {sequence})));
        assert.equal(results.filter(r => r.status === 'fulfilled').length, 1);
        const loser = results.find(r => r.status === 'rejected');
        assert.equal(loser.reason.code, 'EEXIST');
        assert.equal((await readMailbox(file)).sequence, results.findIndex(r => r.status === 'fulfilled') + 1);
        assert.deepEqual(await fs.readdir(root), ['reply.json']);
    } finally { await cleanup(root); }
});

test('stage cleanup failure is disclosed without replacing the original publication error',async()=>{
    const {root,file}=await fixture(),link=fs.link,unlink=fs.unlink;
    const primary=Object.assign(new Error('original publication refusal'),{code:'EINVAL'}),cleanupFailure=Object.assign(new Error('owned stage cleanup refused'),{code:'EACCES'});
    try{
        await publishMailbox(file,{original:true});
        fs.link=async()=>{throw primary;};fs.unlink=async()=>{throw cleanupFailure;};
        await assert.rejects(publishMailbox(file,{unpublished:true}),error=>error===primary);
        assert.equal(primary.cause,cleanupFailure);assert.deepEqual(primary.cleanupErrors,[cleanupFailure]);
        assert.deepEqual(await readMailbox(file),{original:true});
        const retained=(await fs.readdir(root)).filter(name=>name.endsWith('.stage'));
        assert.equal(retained.length,1,'An unremoved owned stage remains explicit failed-cleanup evidence');
        assert.deepEqual(JSON.parse(await fs.readFile(path.join(root,retained[0]),'utf8')),{unpublished:true});
    }finally{fs.link=link;fs.unlink=unlink;await cleanup(root);}
});

test('read close failure preserves malformed JSON as primary and still rejects a successful read',async()=>{
    const {root,file}=await fixture(),open=fs.open,closeFailure=Object.assign(new Error('read handle close refused'),{code:'EACCES'});
    try{
        await fs.writeFile(file,'{"incomplete":');
        fs.open=async(...args)=>{const handle=await open(...args),close=handle.close.bind(handle);handle.close=async()=>{await close();throw closeFailure;};return handle;};
        await assert.rejects(readMailbox(file),error=>error instanceof SyntaxError&&error.cause===closeFailure&&error.cleanupErrors.length===1&&error.cleanupErrors[0]===closeFailure);
        await fs.writeFile(file,'{"complete":true}');
        await assert.rejects(readMailbox(file),error=>error===closeFailure);
    }finally{fs.open=open;await cleanup(root);}
});
