local function map(l, f)
  local r = {}
  for i = 1, #l do
    r[i] = f(l[i])
  end
  return r
end
local function filter(l, f)
  local r = {}
  for i = 1, #l do
    if f(l[i]) then
      r[#r + 1] = l[i]
    end
  end
  return r
end
local function reduce(l, f, a)
  for i = 1, #l do
    a = f(a, l[i])
  end
  return a
end
local list = {}
for i = 0, 999 do
  list[#list + 1] = i
end
local total = 0
for r = 0, 1499 do
  total =
    total +
    reduce(
      filter(
        map(
          list,
          function(x)
            return x * 2 + r
          end
        ),
        function(x)
          return x % 3 == 0
        end
      ),
      function(a, b)
        return a + b
      end,
      0
    )
end
print(total)
