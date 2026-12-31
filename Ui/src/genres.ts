import type {Library,Row,Video} from './native'

export type Labels={genres:string[];date:string;imdb?:string}
export type Index=ReadonlyMap<number,Labels>
export type Summary={year?:string;releaseDate?:string;genres?:string}
const unused=/^(?:n\/a|not available|none|null|unknown|undefined|misc|local|stream|audio|shows|movies|home|search|recently added|continue watching)$/i
const year=/\b(?:18|19|20)\d{2}\b/

// Only public categories and a release date are needed to organise the shelves.
// Keep them apart from the much smaller cast and synopsis cache.
export function labels(summary:Summary,imdb?:string,previous?:Labels):Labels{
  const known=previous?.imdb===imdb?previous:undefined
  const names=new Map<string,string>()
  for(const raw of (summary.genres||'').replace(/\bn\/a\b/ig,'').split(/[,|;/]/)){
    const name=raw.trim().replace(/\s+/g,' ')
    if(!name||unused.test(name)||name.length>40||!/^[\p{L}\p{M}\p{N} &.'’\-]+$/u.test(name))continue
    const key=name.toLowerCase()
    if(!names.has(key))names.set(key,name)
    if(names.size===10)break
  }
  const full=summary.releaseDate?.match(/^((?:18|19|20)\d\d-[01]\d-[0-3]\d)(?:T|$)/)?.[1]||''
  const day=full?Date.parse(full):NaN
  const date=Number.isFinite(day)&&new Date(day).toISOString().startsWith(full)?full:''
  const y=summary.year?.match(year)?.[0]||''
  return {genres:names.size?[...names.values()]:known?.genres||[],imdb,
    date:date&&(!y||date.startsWith(y))?date:known?.date&&(!y||known.date.startsWith(y))?known.date:y}
}

export function grouped(rows:Row[],items:Video[],index:Index|undefined,enabled:boolean){
  const local:Row[]=[]
  const buckets=new Map<string,{title:string;rows:Row[]}>()
  // Use the provider's first valid genre for the matched title. Keep all
  // the other labels for Details and next-movie matching. Pick the first
  // known episode in series order so resuming a show cannot move its shelf.
  const titles=new Map<string,string>()
  const primary=rows.map(row=>{
    if(!enabled||!index?.size||items[row.current].audioOnly)return
    let known:string|undefined
    for(const i of row.entries){
      const item=items[i]
      const match=index.get(item.id)
      const id=item.metadataId||match?.imdb
      known ||= id
      if(!match?.genres.length||item.metadataId&&match.imdb!==item.metadataId)continue
      const name=match.genres[0]
      if(id&&!titles.has(id))titles.set(id,name)
      return {id,name}
    }
    if(known)return {id:known}
  })
  for(const [i,row] of rows.entries()){
    if(items[row.current].audioOnly)continue
    const info=primary[i]
    const name=info?.id?titles.get(info.id):info?.name
    if(!name){
      if(!items[row.current].stream)local.push(row)
      continue
    }
    const key=name.toLowerCase()
    let group=buckets.get(key)
    if(!group){group={title:name,rows:[]};buckets.set(key,group)}
    group.rows.push(row)
  }
  const groups=[...buckets.values()].sort((a,b)=>a.title.localeCompare(b.title))
  if(local.length)groups.push({title:'Local',rows:local})
  return groups
}

function movie(v:Video,index:Index|undefined){
  const info=index?.get(v.id)
  const match=v.title.match(/\s+\(?((?:18|19|20)\d{2})\)?$/)
  const title=(match?v.title.slice(0,match.index):v.title).toLowerCase().normalize('NFKC')
  // Keep meaningful short series names and hyphenated names (e.g. X-Men).
  const stem=title.replace(/^([\p{L}\p{M}]+-[\p{L}\p{M}]+)\s+.+$/u,'$1')
  const root=stem.split(/\s+[-–—]\s+|[:：]/,1)[0].replace(/\b(?:part|chapter|vol(?:ume)?)\.?\s*(?=\d|[ivx]+\b)/g,'')
    .replace(/[^\p{L}\p{M}\p{N}]+/gu,' ').trim()
  const part=root.match(/ (?:([1-9]\d?)|(i{1,3}|iv|v|vi{1,3}|ix|x))$/)
  const ordinal=part?Number(part[1])||['','i','ii','iii','iv','v','vi','vii','viii','ix','x'].indexOf(part[2]):1
  return {id:v.id,imdb:info?.imdb||v.metadataId,date:info?.date||match?.[1]||'',
    genres:info?.genres.map(g=>g.toLowerCase())||[],name:part?root.slice(0,part.index):root,ordinal}
}
function family(a:string,b:string){
  if(!a||!b)return false
  if(a===b)return true
  const shorter=a.length<b.length?a:b,longer=shorter===a?b:a
  return shorter.includes(' ')&&shorter.length>=5&&!/^(the|an|a) \S+$/.test(shorter)&&longer.startsWith(shorter+' ')
}

// Require forward progress. Same-year releases need an actual release date
// or an explicit sequel number. Unknown films never trigger random playback.
export function nextMovie(item:Video,library:Library,index?:Index){
  if(item.episode!=null||item.audioOnly||item.stream)return
  const from=movie(item,index)
  let best:{item:Video;score:number;date:string;part:number}|undefined
  for(const row of library.rows){
    const v=library.items[row.current]
    if(!v||v.id===item.id||v.id<=0||v.id===2147483647||v.audioOnly||v.stream||v.episode!=null)continue
    const to=movie(v,index)
    if(from.imdb&&from.imdb===to.imdb)continue
    const same=family(from.name,to.name)
    const overlap=from.genres.some(g=>to.genres.includes(g))
    if(!same&&!overlap)continue
    const comparable=from.date&&to.date
    const precision=Math.min(from.date.length,to.date.length)
    const order=comparable?to.date.slice(0,precision).localeCompare(from.date.slice(0,precision)):0
    if(order<0||(!order&&!(same&&to.ordinal>from.ordinal)))continue
    const score=(same?0:2)+(comparable?0:1)
    const date=to.date||'9999'
    if(!best||score<best.score||score===best.score&&
        (date<best.date||date===best.date&&(to.ordinal<best.part||to.ordinal===best.part&&v.id<best.item.id))){
      best={item:v,score,date,part:to.ordinal}
    }
  }
  return best?.item
}
