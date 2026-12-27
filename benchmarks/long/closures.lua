local function counter()
  local n = 0
  return function()
    n = n + 1
    return n
  end
end
local t = 0
for i = 1, 100000 do
  local c = counter()
  for j = 1, 20 do
    t = t + c()
  end
end
print(t)
