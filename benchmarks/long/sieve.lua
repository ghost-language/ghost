local function sieve(n)
  local f = {}
  for i = 0, n do
    f[i] = true
  end
  local c = 0
  for i = 2, n do
    if f[i] then
      c = c + 1
      for j = i * i, n, i do
        f[j] = false
      end
    end
  end
  return c
end
local t = 0
for r = 1, 10 do
  t = t + sieve(500000)
end
print(t)
