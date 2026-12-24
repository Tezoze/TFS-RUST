-- Print the monsters of a TFS 1.x data pack (`Game.createMonsterType` scripts) as JSON lines.
-- Constants become their names. Usage: lua5.4 dump_tfs_monsters.lua LIST_OF_FILES
local function j(v)
  local t=type(v)
  if t=='string' then return '"'..v:gsub('[%c"\\]',function(c)return string.format('\\u%04x',c:byte())end)..'"' end
  if t~='table' then return tostring(v) end
  local o,n={},#v
  if n>0 then local arr={} for i=1,n do arr[i]=j(v[i]) end o[1]='"_":['..table.concat(arr,',')..']' end
  for k,x in pairs(v) do if type(k)=='string' and type(x)~='function' then o[#o+1]=j(k)..':'..j(x) end end
  return '{'..table.concat(o,',')..'}'
end
for f in io.lines(arg[1]) do
  local h=io.open(f,'rb'); local s=h:read('a'); h:close()
  local name
  local env=setmetatable({Game={createMonsterType=function(n) name=n return {register=function(_,m) print(j{file=f,name=n,m=m}) end} end},
    bit=bit32,math=math,ipairs=ipairs,pairs=pairs,string=string,table=table,tostring=tostring},{__index=function(_,k) return k end})
  local c,e=load(s,f,'t',env)
  local ok,e2=pcall(c or function() error(e) end)
  if not ok then io.stderr:write(f..': '..tostring(e2)..'\n') end
end
