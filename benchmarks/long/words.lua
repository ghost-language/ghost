local w = {}
for i = 0, 4999 do
  w[#w + 1] = "w" .. tostring(i * 7919 % 1000)
end
local t = table.concat(w, " ")
local total = 0
for r = 1, 100 do
  local c = {}
  for x in t:gmatch("[^ ]+") do
    c[x] = (c[x] or 0) + 1
  end
  for k, v in pairs(c) do
    total = total + v * #k
  end
end
print(total)
