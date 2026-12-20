// node src/timing.test.js [path-to-local-benchmark.json]
const assert = require('node:assert/strict')
const T = require('./timing.js')
const lines = [{startMs:0,text:'one two'},{startMs:1000,text:'three four'}]
const track = {title:'Test',artist:'Fixture',durationMs:2000}
const frames = Array.from({length:200},(_,i) => [10*i,i===50?-20:-42,-40,0])
const data = {lines,track,frames,startedAtMs:0,stoppedAtMs:2000}
const entry = T.learn(data)
assert.deepEqual(entry.rows[0],[0,500,930])
assert(T.usable(entry,lines,2000))
assert.equal(T.plan(lines,0,2000,entry.rows[0]).source,'cached')
assert.equal(T.plan(lines,0,2000,[0,990,10]).source,'estimated')
assert.equal(T.plan([lines[0],{...lines[1],startMs:2000}],0,2000).source,'pace')
assert.notEqual(T.key(track,lines),T.key({...track,album:'live'},lines))
assert.notEqual(T.key(track,lines),T.key(track,lines.slice().reverse()))
assert(!T.usable(entry,[lines[0],{...lines[1],startMs:1800}],2000))
assert.equal(T.learn({...data,frames:frames.slice(0,100)}),null)
assert.equal(T.learn({...data,frames:frames.map(([t])=>[t,-100,-100])}),null)
assert.equal(T.learn({...data,frames:frames.slice().reverse()}),null)
assert.equal(T.learn({...data,lines:[lines[0],lines[0]]}),null)
assert.equal(T.learn({...data,frames:frames.map(([t,v,b])=>[t,v,t===500?-5:b])}).rows[0][1],465)
const supplied = {...lines[0],parts:[{text:'one',startMs:40},{text:'two',startMs:610}]}
assert.deepEqual(T.plan([supplied,lines[1]],0,2000,entry.rows[0]).cues,[40,610,1000])
assert.equal(T.plan([{...supplied,partsEstimated:true},lines[1]],0,2000).source,'estimated')
assert.equal(T.plan([{...supplied,text:'other text'},lines[1]],0,2000).source,'estimated')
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
  assert.equal((second.starts || second)[1],500)
  assert.equal(context.bench.schedules[1].source,'cached')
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
