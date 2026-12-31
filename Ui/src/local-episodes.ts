import type {Library,Video} from './native'

function isLocalEpisode(video:Video|undefined,forShare:boolean):video is Video {
  // Stream records and online episode metadata are not downloaded videos.
  // Local Share also keeps the native host's existing hidden-item exclusion.
  return !!video&&video.id>0&&video.id!==2147483647&&video.episode!=null&&
    !video.stream&&!video.audioOnly&&(!forShare||!video.hidden)
}

export function localEpisodeGroups(library:Library,forShare=false):Map<number,Video[]> {
  const groups=new Map<number,Video[]>()
  for(const row of library.rows){
    const available=row.entries.map(i=>library.items[i]).filter(v=>isLocalEpisode(v,forShare))
      .sort((a,b)=>(a.season??1)-(b.season??1)||a.episode!-b.episode!||a.id-b.id)
    const seen=new Set<string>()
    const unique=available.filter(v=>{
      const key=(v.season??1)+':'+v.episode
      if(seen.has(key))return false
      seen.add(key)
      return true
    })
    // All copies resolve to the same canonical episode list, including links
    // opened from a duplicate file. Stable IDs break ties without renumbering.
    for(const episode of available)groups.set(episode.id,unique)
  }
  for(const item of library.items)if(isLocalEpisode(item,forShare)&&!groups.has(item.id))groups.set(item.id,[item])
  return groups
}

export function seasonEpisodeCounts(episodes:Video[]):Map<number,number> {
  const counts=new Map<number,number>()
  for(const v of episodes){
    const season=v.season??1
    counts.set(season,(counts.get(season)??0)+1)
  }
  return counts
}

export function episodeAvailability(count:number,total:number):string {
  if(count!==total)return count+' of '+total+' episodes'
  return count+(count===1?' episode':' episodes')
}
