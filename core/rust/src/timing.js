// Pure scheduling functions shared with the offline regression runner.
// The estimate's constants (weak-word weight, comma rest, line budget, lead) were tuned
// against Avalon force-aligned with an offline model (project karaoke/ tools): within
// 250 ms went from 68% to 74% of words, and held on each verse when tuned on the other.
const WavesTiming = (() => {
  const tokens = line => line.text.match(/\S+/g) || []
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v))
  function key(track, lines) {
    // Include the recording and ordered text. Never use a session-local trackId.
    const input = JSON.stringify([track.title, track.artist, track.album, track.durationMs, lines.map(l => l.text)])
    let a = 2166136261, b = 5381
    for (let i = 0; i < input.length; i++) {
      a = Math.imul(a ^ input.charCodeAt(i), 16777619)
      b = Math.imul(b, 33) ^ input.charCodeAt(i)
    }
    return 'v2-' + (a >>> 0).toString(16).padStart(8,'0') + (b >>> 0).toString(16).padStart(8,'0')
  }
  function valid(cues, n, span) {
    if (!Array.isArray(cues) || cues.length !== n+1 || !Number.isFinite(span)) return false
    for (let i=0; i<=n; i++) {
      const v = cues[i]
      if (!Number.isSafeInteger(v) || v < 0 || v > span || (i && v <= cues[i-1])) return false
    }
    return true
  }
  // Only for generated boundaries. Reserve a millisecond for every remaining
  // word, including when rounding pushes two boundaries against the end.
  function fit(cues, n, span) {
    if (valid(cues,n,span)) return cues
    if (!Array.isArray(cues) || cues.length !== n+1 || !Number.isSafeInteger(span) || span < n) return null
    const stop = clamp(cues[n],n,span)
    const result = []
    for (let i=0; i<=n; i++) {
      if (!Number.isSafeInteger(cues[i])) return null
      result.push(clamp(cues[i],i ? result[i-1]+1 : 0,stop-(n-i)))
    }
    return result
  }
  function plan(lines, i, duration, cached) {
    const line = lines[i], words = tokens(line), n = words.length
    const next = lines[i+1]?.startMs ?? duration
    const span = next - line.startMs
    if (!n || span < n) return null
    const parts = line.parts
    const end = line.endMs > line.startMs ? Math.min(next,line.endMs) : next
    const limit = end - line.startMs
    if (!Number.isSafeInteger(limit) || limit < n) return null
    if (!line.partsEstimated && Array.isArray(parts) && parts.length === n &&
        parts.every((p,j) => typeof p?.text === 'string' && Number.isSafeInteger(p.startMs) && p.text.trim().toLowerCase() === words[j].toLowerCase())) {
      const cues = [...parts.map(p => p.startMs - line.startMs), end - line.startMs]
      if (valid(cues,n,span)) return {source:'provided', cues}
    }
    if (valid(cached,n,limit)) return {source:'cached', cues:cached}
    const open = i+1 < lines.length && next === duration && end === duration
    const rates = []
    for (let j = Math.max(0,i-5); j < i; j++) {
      const rate = (lines[j+1].startMs-lines[j].startMs)/tokens(lines[j]).length
      if (rate >= 75 && rate <= 650) rates.push(rate)
    }
    rates.sort((a,b) => a-b)
    const pace = clamp(rates[Math.floor(rates.length/2)] ?? 225, 115, 320)
    // A chant like "skate, four, skate, four" is spread over its whole line on
    // purpose. Don't squeeze it into the time ordinary words would take.
    const unique = new Set(words.map(w => w.toLowerCase().replace(/[^a-z0-9']/g,''))).size
    const chant = n >= 4 && unique * 2 <= n
    const budget = Math.min((end-line.startMs)*0.93, open ? pace*n*0.88 : chant ? Infinity : 300+n*300)
    const weights = words.map(w => {
      const token = w.toLowerCase().replace(/[^a-z']/g,'')
      const syllables = token.replace(/e$/,'').match(/[aeiouy]+/g)?.length || 1
      const weak = /^(the|a|of|to|in|it|my|on|is|and|or)$/.test(token)
      return syllables * (weak ? 0.75 : 1) + (/[,.!?]$/.test(w) ? 0.6 : 0)
    })
    const total = weights.reduce((a,b) => a+b,0)
    let elapsed = 0
    // Synced lines are stamped a little before the voice comes in: the first word
    // starts about 60 ms after the line does.
    const lead = Math.min(60, Math.round((end-line.startMs)*0.05))
    const raw = [0,...weights.map(w => Math.round(budget*(elapsed+=w)/total))].map(t => t+lead)
    const cues = fit(raw,n,limit)
    return cues ? {source:open ? 'pace' : 'estimated', cues} : null
  }

  // Restrict onset adjustments to a small, non-overlapping window around
  // each internal boundary. A drum hit is not proof of a vocal onset.
  function refine(cues, start, frames) {
    const result = cues.slice()
    for (let j=1; j<cues.length-1; j++) {
      const radius = Math.min(90, (cues[j]-cues[j-1])*0.4, (cues[j+1]-cues[j])*0.4)
      let best = 0
      for (let k=2; k<frames.length; k++) {
        const [t,voice,bass,flux] = frames[k], prev = frames[k-2]
        const distance = Math.abs(t-start-cues[j])
        if (distance > radius || t-prev[0] > 30 || voice < -65) continue
        const rise = voice-prev[1], kick = Math.max(0,bass-prev[2])
        const score = Math.min(rise,12) + Math.min(flux ?? 0,8)*0.5 - kick*0.8 - 5 - distance/18
        if (rise >= 3 && score > best) {
          best = score
          result[j] = t-start
        }
      }
    }
    return result
  }
  function learn(data) {
    const {lines, frames, track:{durationMs:d}} = data
    if (!lines.length || !Number.isSafeInteger(d) || d <= 0 || data.startedAtMs > 1000 || data.stoppedAtMs < d-1000 ||
        !frames.length || frames[0][0] > 1000 || frames.at(-1)[0] < d-1000 ||
        frames.length < d*0.09 || frames.every(f => f[1] < -65) ||
        frames.some(([t],i) => !Number.isSafeInteger(t) || (i && (t <= frames[i-1][0] || t-frames[i-1][0] > 350))) ||
        lines.some((l,i) => !Number.isSafeInteger(l.startMs) || l.startMs < 0 ||
          l.startMs >= d || (i && l.startMs <= lines[i-1].startMs))) return null
    let k=0
    const rows = lines.map((line,i) => {
      const end = lines[i+1]?.startMs ?? d
      const p = plan(lines,i,d)
      const from = k
      while (k<frames.length && frames[k][0]<end) k++
      if (!p || p.source === 'provided') return p?.cues ?? null
      return refine(p.cues,line.startMs,frames.slice(from,k))
    })
    return {key:key(data.track,lines), starts:lines.map(l => l.startMs), rows}
  }
  function usable(entry,lines,d) {
    return Array.isArray(entry?.starts) && Array.isArray(entry.rows) &&
      entry.starts.length === lines.length && entry.rows.length === lines.length &&
      entry.starts.every((v,i) => Number.isSafeInteger(v) && v >= 0 && v < d &&
        (!i || v > entry.starts[i-1]) && (lines[i].startMs === d || Math.abs(lines[i].startMs-v) <= 600))
  }
  return {plan,learn,key,usable,valid,fit}
})()
if (typeof module !== 'undefined') module.exports = WavesTiming
