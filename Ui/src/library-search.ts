import type {Library,Row} from './native'

// Fold Latin accents and title separators while keeping vowel marks in
// scripts such as Tamil and Sinhala. Only local library titles are indexed.
function normalize(title:string){
  return title.normalize('NFKD').toLowerCase().replace(/[\u0300-\u036f]/g,'')
    .replace(/[\p{P}\s]+/gu,' ').trim()
}

export function indexTitles({items,rows}:Library) {
  return rows.map(row=>{
    const titles=new Set(row.entries.map(i=>items[i].title))
    return {row,names:Array.from(titles,title=>{
      const text=normalize(title)
      return {text,joined:text.replaceAll(' ','')}
    })}
  })
}

export function searchTitles(index:ReturnType<typeof indexTitles>,query:string){
  const phrase=normalize(query)
  const words=phrase.split(' '),joined=words.join('')
  // Keep native library order within each rank and return one card per show.
  const matches:Row[][]=[[],[],[]]
  for(const {row,names} of index){
    let rank=matches.length
    for(const name of names){
      if(name.joined===joined){rank=0;break}
      if(name.joined.startsWith(joined))rank=1
      else if(rank>2&&(name.joined.includes(joined)||words.every(word=>name.text.includes(word))))rank=2
    }
    matches[rank]?.push(row)
  }
  return matches.flat()
}
