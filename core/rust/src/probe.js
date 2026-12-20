// Offline diagnostics only. Run "node probe.js benchmark.json skate".
// No cache writes. Band levels are not phoneme probabilities.
const T = require('./timing.js')

function recover(run) {
  if (run.lines.length) return run
  const starts = run.revisions?.at(-1)?.starts
  if (!starts?.length) throw Error('Missing line times')
  const schedules = new Map(run.schedules.map(s => [s.line,s]))
  const groups = starts.map(() => [])
  for (const w of run.words) {
    if (!groups[w.line] || !Number.isInteger(w.word) || w.word<0 ||
        !w.text?.trim() || groups[w.line][w.word] !== undefined) throw Error('Invalid word index or text')
    groups[w.line][w.word] = w.text
  }
  const lines = starts.map((startMs,i) => {
    const s = schedules.get(i), row = groups[i]
    if (!row.length || s?.startMs !== startMs || s.offsets.length !== row.length+1 ||
        row.filter(Boolean).length !== row.length) throw Error('Incomplete line '+(i+1))
    return {startMs,text:row.join(' ')}
  })
  return {...run,lines}
}

// Look for sustained high-band energy followed by a mid-band rise.
// A single hi-hat or a bass transient alone should not qualify. This is
// a candidate window for listening tests, not proof that a word occurred.
function cluster(frames, center) {
  const f = frames.filter(([t]) => t>=center-250 && t<=center+320)
  if (f.some(x => x[4]?.length!==12)) return null
  const high = i => Math.max(...f[i][4].slice(9))
  const mid = i => Math.max(...f[i][4].slice(2,7))
  let best = null
  for (let i=2;i+8<f.length;i++) {
    const t=f[i][0]
    if (Math.abs(t-center)>180 || high(i)<-60 || high(i)-high(i-2)<7 ||
        f[i][2]-f[i-2][2]>6) continue
    let hiss=0
    for (let j=i;j<i+8;j++) if (high(j)>-60 && high(j)>=mid(j)-2) hiss++
    if (hiss<5) continue
    for (let j=i+6;j+2<f.length && f[j][0]-t<=240;j++) {
      if (f[j+2][0]-t > (j+2-i)*10+15) break
      const rise=Math.min(mid(j),mid(j+1),mid(j+2))-mid(i)
      if (rise<6 || mid(j)<high(j)+3 || f[j][2]-f[i][2]>6) continue
      const score=hiss+Math.min(12,rise)-Math.abs(t-center)/20
      if (!best || score>best.score) best={highMs:t,midMs:f[j][0],score}
      break
    }
  }
  return best
}

// CTC Viterbi alignment for a short phrase with model-supplied frame
// probabilities. Each word is an ordered list of phone labels. Repeating
// a label requires an intervening blank. Never feed the dB frames here.
function align(words, probabilities, hopMs, blank='_') {
  if (!words.length || !probabilities.length || !(hopMs>0) ||
      words.some(w=>!w.length || w.includes(blank))) return null
  const labels=[blank], owners=[-1]
  words.forEach((phones,w)=>phones.forEach(p=>{
    labels.push(p,blank)
    owners.push(w,-1)
  }))
  const n=labels.length
  if (n*probabilities.length>4000000) throw Error('Split into shorter phrases')
  let prev=new Float64Array(n).fill(-Infinity)
  prev[0]=0
  const path=[]
  for (const frame of probabilities) {
    const next=new Float64Array(n).fill(-Infinity), step=new Uint8Array(n)
    for (let s=0;s<n;s++) {
      const p=frame[labels[s]] ?? 0
      if (!Number.isFinite(p) || p<0 || p>1) throw Error('Expected phone probabilities')
      if (!p) continue
      let from=s
      if (s && prev[s-1]>prev[from]) from=s-1
      if (s>=2 && labels[s]!==blank && labels[s]!==labels[s-2] && prev[s-2]>prev[from]) from=s-2
      next[s]=prev[from]+Math.log(p)
      step[s]=s-from
    }
    path.push(step)
    prev=next
  }
  let s=prev[n-1]>prev[n-2]?n-1:n-2
  if (!Number.isFinite(prev[s])) return null
  const spans=words.map(()=>({}))
  for (let t=path.length-1;t>=0;t--) {
    const w=owners[s]
    if (w>=0) {
      spans[w].startMs=t*hopMs
      spans[w].endMs ??= (t+1)*hopMs
    }
    s-=path[t][s]
  }
  return spans
}
module.exports={recover,cluster,align}

if (require.main===module) {
  const raw=JSON.parse(require('node:fs').readFileSync(process.argv[2],'utf8'))
  const run=recover(raw)
  const query=(process.argv[3]||'skate').toLowerCase()
  const schedules=new Map(run.schedules.map(s=>[s.line,s]))
  const hits=run.words.filter(w=>w.text.toLowerCase().replace(/[^a-z']/g,'')===query)
  console.log({recovered:!raw.lines.length,lines:run.lines.length,words:run.words.length,
    planRows:T.learn(run)?.rows.length ?? 0, hits:hits.length})
  for (const w of hits) {
    const s=schedules.get(w.line)
    if (!s) continue
    const cue=s.startMs+s.offsets[w.word]
    const evidence=/^s[ktp]/.test(query)?cluster(run.frames,cue):null
    console.log({line:w.line+1,word:w.word+1,cue,lit:w.litMs,full:w.fullMs,evidence})
  }
}
