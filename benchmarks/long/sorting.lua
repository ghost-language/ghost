local seed = 1
local function nxt()
  seed = seed * 16807 % 2147483647
  return seed
end
local sum = 0
for r = 1, 20 do
  local l = {}
  for i = 1, 20000 do
    l[i] = {key = nxt() % 100000}
  end
  local a = {}
  for i = 1, #l do
    a[i] = l[i]
  end
  table.sort(
    a,
    function(x, y)
      return x.key < y.key
    end
  )
  sum = sum + a[101].key + a[20000].key
  local n = {}
  for i = 1, #l do
    n[i] = l[i].key
  end
  table.sort(n)
  sum = sum + n[5001]
end
print(sum)
