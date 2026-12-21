// node src/timing.test.js [path-to-local-benchmark.json]
const assert = require('node:assert/strict')
const T = require('./timing.js')
const lines = [{startMs:0,text:'one two'},{startMs:1000,text:'three four'}]
const track = {title:'Test',artist:'Fixture',durationMs:2000}
const frames = Array.from({length:200},(_,i) => [10*i,i===54?-20:-42,-40,0])
const data = {lines,track,frames,startedAtMs:0,stoppedAtMs:2000}
const entry = T.learn(data)
assert.deepEqual(entry.rows[0],[50,540,950])
assert(T.usable(entry,lines,2000))
assert.equal(T.plan(lines,0,2000,entry.rows[0]).source,'cached')
assert.equal(T.plan(lines,0,2000,[0,990,10]).source,'estimated')
assert.equal(T.plan([lines[0],{...lines[1],startMs:2000}],0,2000).source,'pace')
// A repeated chant uses its whole line instead of a few hundred ms per word.
const chant = [{startMs:0,text:'Skate, four, skate, four, skate, four, skate, four'},{startMs:14000,text:'next'}]
assert(T.plan(chant,0,20000).cues[8] > 12000)
assert(T.plan([{startMs:0,text:'one two three four five six seven eight'},{startMs:14000,text:'next'}],0,20000).cues[8] < 4000)
assert.notEqual(T.key(track,lines),T.key({...track,album:'live'},lines))
assert.notEqual(T.key(track,lines),T.key(track,lines.slice().reverse()))
assert(!T.usable(entry,[lines[0],{...lines[1],startMs:1800}],2000))
assert.equal(T.learn({...data,frames:frames.slice(0,100)}),null)
assert.equal(T.learn({...data,frames:frames.map(([t])=>[t,-100,-100])}),null)
assert.equal(T.learn({...data,frames:frames.slice().reverse()}),null)
assert.equal(T.learn({...data,lines:[lines[0],lines[0]]}),null)
assert.equal(T.learn({...data,frames:frames.map(([t,v,b])=>[t,v,t===540?-5:b])}).rows[0][1],T.plan(lines,0,2000).cues[1])
const supplied = {...lines[0],parts:[{text:'one',startMs:40},{text:'two',startMs:610}]}
assert.deepEqual(T.plan([supplied,lines[1]],0,2000,entry.rows[0]).cues,[40,610,1000])
assert.equal(T.plan([{...supplied,partsEstimated:true},lines[1]],0,2000).source,'estimated')
assert.equal(T.plan([{...supplied,text:'other text'},lines[1]],0,2000).source,'estimated')
for (let n=1; n<=32; n++) {
  const text = [...Array(n-1).fill('a'),'extraordinary'].join(' ')
  for (let span=n; span<=n+100; span++) {
    const p = T.plan([{startMs:0,text}],0,span)
    assert(T.valid(p.cues,n,span))
  }
}
assert.equal(T.plan([{...lines[0],endMs:1}],0,2000),null)
assert.equal(T.plan([{...lines[0],endMs:500}],0,2000,entry.rows[0]).source,'estimated')
assert.equal(T.plan([{...supplied,parts:[null,null]}],0,2000).source,'estimated')
assert(!T.valid([0,,100],2,100))
assert(!T.usable({starts:'00',rows:[]},lines,2000))
assert.equal(T.learn({...data,frames:frames.map(([t,...f])=>[t+0.5,...f])}),null)
// Exercise the host adapter with both player cue formats.
const host = require('node:fs').readFileSync(__dirname+'/host.js','utf8')
const adapter = host.slice(host.indexOf('  let displayed ='),host.indexOf('  function showLines('))
for (const original of [[0,600,1200],{starts:[0,600],ends:[550,1200]}]) {
  const row = {}
  const context = {WavesTiming:T, window:{estimateCues:()=>original}, current:track,
    lyrics:{children:[row],querySelector:()=>row}, bench:{schedules:[]}, songNow:()=>0, lines, entry}
  require('node:vm').runInNewContext(adapter+'; displayed = lines',context)
  const estimate = context.window.estimateCues
  const first = estimate(['one','two'],1000)
  assert.equal(Array.isArray(first),Array.isArray(original))
  require('node:vm').runInNewContext('replay = entry',context)
  const second = estimate(['one','two'],1000)
  assert.equal((second.starts || second)[1],entry.rows[0][1])
  assert.equal(context.bench.schedules[1].source,'cached')
  context.songNow = () => 200
  context.entry = {rows:[[1,2,500]]}
  require('node:vm').runInNewContext('replay = entry',context)
  const late = estimate(['one','two'],1000)
  assert.deepEqual(Array.from(late.starts || late),late.starts ? [201,202] : [201,202,500])
  if (late.ends) assert.deepEqual(Array.from(late.ends),[202,500])
  context.lines = [supplied,lines[1]]
  require('node:vm').runInNewContext('displayed = lines',context)
  const real = estimate(['one','two'],1000)
  assert.deepEqual(Array.from(real.starts || real),real.starts ? [40,610] : [40,610,1000])
  if (late.starts) {
    context.lines = [{...lines[0],endMs:2}]
    context.songNow = () => 0
    require('node:vm').runInNewContext('displayed = lines; replay = null',context)
    const tight = estimate(['one','two'],2)
    assert.deepEqual(Array.from(tight.starts),[0,1])
    assert.deepEqual(Array.from(tight.ends),[1,2])
  }
}
{
  let reads = 0
  const pending = []
  const ctx = {measure:()=>reads++,requestAnimationFrame:fn=>pending.push(fn)}
  const queue = host.slice(host.indexOf('  let pendingMeasure'),host.indexOf('  const observer = new ResizeObserver'))
  require('node:vm').runInNewContext(queue,ctx)
  for (let i=0; i<30; i++) ctx.queueMeasure()
  assert.equal(pending.length,1)
  pending.shift()()
  ctx.queueMeasure()
  pending.shift()()
  assert.equal(reads,2)
}
console.log('Timing regression checks passed')
if (process.argv[2]) {
  const run = JSON.parse(require('node:fs').readFileSync(process.argv[2],'utf8'))
  const plan = T.learn(run)
  assert(plan,'Incomplete or discontinuous benchmark')
  let starts=0, shifted=0, total=0, sampled=0
  run.lines.forEach((line,i) => {
    const end = run.lines[i+1]?.startMs ?? run.track.durationMs
    const cues = plan.rows[i]
    const initial = T.plan(run.lines,i,run.track.durationMs).cues
    const words = line.text.match(/\S+/g) || []
    assert(T.valid(cues,words.length,end-line.startMs))
    const replay = T.plan(run.lines,i,run.track.durationMs,cues)
    assert.deepEqual(replay.cues,cues)
    total += words.length
    for (let j=0;j<words.length;j++) {
      starts++
      if (cues[j] !== initial[j]) shifted++
      // Model 60 Hz paint opportunities with final line bounds, no stalls.
      const first = (Math.floor((line.startMs+cues[j])*60/1000)+1)*1000/60
      if (first < line.startMs+cues[j+1]) sampled++
    }
  })
  console.log({lines:run.lines.length,total,recorded:run.words.filter(w=>w.litMs!=null).length,
    scheduled:starts,simulated60Hz:sampled,adjustedBoundaries:shifted})
}

// Run the actual recorder and event handlers without Spotify or a WebView.
function recorder() {
  const messages = [], notices = []
  const ctx = {
    window:{}, current:{...track,trackId:'a',durationMs:140858},
    anchor:{positionMs:0,playing:false,at:0}, performance:{now:()=>0},
    benchButton:{setAttribute(){},removeAttribute(){}}, appearance:{hidden:true},
    lyrics:{hidden:false,replaceChildren(){},addEventListener(){},querySelector:()=>null,children:[],classList:{add(){},remove(){}}},
    panel:{removeAttribute(){},toggleAttribute(){}},
    waiting:{}, library:{hidden:true}, idle:false, get:()=>({onchange(){}}),
    document:{documentElement:{style:{setProperty(){}}},addEventListener:(type,f)=>{ctx.keydown=f}}, spotifyState:'on',
    MutationObserver:class {observe(){} disconnect(){}}, activeSchedule:null,
    displayed:lines, replay:null, WavesTiming:T, notify:t=>notices.push(t),
    send:m=>messages.push(m), stopClock:()=>{ctx.anchor=null}, loadLines(){},
    receive(){}, fitTitles(){}, updateClock(){}, remember(){}, recordRevision(){}
  }
  require('node:vm').runInNewContext(host.slice(host.indexOf('  let bench = null'),host.indexOf('  // Search runs'))+
    host.slice(host.indexOf('  window.deliver ='),host.indexOf('  // Title, artist or album')),ctx)
  ctx.benchButton.onclick()
  const deliver = (type,payload)=>ctx.window.deliver({type,payload})
  return {
    repopulate:()=>{ctx.displayed=lines},
    track:(changes={})=>deliver('track_updated',{...ctx.current,trackId:'b',durationMs:140000,...changes}),
    tick:positionMs=>deliver('timeline_tick',{trackId:ctx.current.trackId,playing:true,positionMs}),
    batch:()=>ctx.window.benchFrames({frames:[[-40,-50,2,[]]],ago:0}),
    tap:()=>ctx.window.benchFrames({frames:[],ago:0,taps:[30]}),
    stop:()=>ctx.benchButton.onclick(), messages, notices,
    saves:()=>messages.filter(m=>m.startsWith('bench:save:')).map(m=>JSON.parse(m.slice(11)))
  }
}
{
  const r = recorder()
  r.track()
  assert(!r.messages.includes('bench:off'), 'Recorder disarmed on duration correction: '+r.notices.join(', '))
  r.repopulate()
  r.tick(500)
  r.batch()
  r.tap()
  r.tick(139500)
  r.batch()
  r.track({trackId:'c',durationMs:141000})
  r.tick(0)
  assert.equal(r.saves().length,1)
  assert.equal(r.saves()[0].frames.length,2)
  assert.equal(r.saves()[0].stopReason,'repeat')
  assert.equal(r.saves()[0].track.durationMs,140000)
  assert.equal(r.saves()[0].lines.length,2)
  assert.equal(r.saves()[0].taps.length,1)
  assert.equal(r.saves()[0].lastLines,undefined)
}
{
  const r = recorder()
  r.track({title:'Other song'})
  assert.equal(r.saves()[0].stopReason,'track-change')
  assert.equal(r.saves()[0].frames.length,0)
}
for(const reason of ['manual','ended']) {
  const r = recorder()
  r.tick(500)
  r.batch()
  if (reason==='manual') r.stop()
  else r.tick(140858)
  assert.equal(r.saves()[0].stopReason,reason)
  assert.equal(r.saves()[0].frames.length,1)
}
console.log('Recorder lifecycle checks passed')

const {recover,cluster,align}=require('./probe.js')
const phones=['S','K','EY','T']
const emissions='_ S K EY EY T _ S K EY T _'.split(' ').map(p=>({[p]:1}))
assert.deepEqual(align([phones,phones],emissions,10),[{startMs:10,endMs:60},{startMs:70,endMs:110}])
assert.equal(align([['S'],['S']],[{S:1},{S:1}],10),null)
assert.equal(align([phones],[{_:1},{_:1}],10),null)
assert.equal(align([phones],emissions.slice(0,4),10),null)
const bands=Array.from({length:45},(_,i)=>[i*10,-45,-35,0,
  Array.from({length:12},(_,k)=>k>=9 && i>=10 && i<18?-35:k>=2 && k<7 && i>=22?-32:-60)])
assert.equal(cluster(bands,110).highMs,100)
assert.equal(cluster(bands.map((r,i)=>i>10 && i<18?bands[0].map((x,j)=>j?x:r[0]):r),110),null)
assert.equal(cluster(bands.map(r=>r.slice(0,4)),110),null)
const incomplete={lines:[],revisions:[{starts:[0]}],schedules:[{line:0,startMs:0,offsets:[0,100,200]}],
  words:[{line:0,word:0,text:'one'}]}
assert.throws(()=>recover(incomplete))
incomplete.words.push({line:0,word:1,text:'two'})
assert.equal(recover(incomplete).lines[0].text,'one two')
console.log('Recovery, acoustic probe and CTC checks passed')
