local Point = {}
Point.__index = Point

function Point.new(x, y) return setmetatable({ x = x, y = y }, Point) end

local total = 0
for i = 0, 4999999 do
  local point = Point.new(i, 1)
  total = total + point.x + point.y
end

print(total)
