local Entity = {}
Entity.__index = Entity

function Entity.new(x, y, vx, vy)
  return setmetatable({ x = x, y = y, vx = vx, vy = vy }, Entity)
end

function Entity:update(dt)
  self.x = self.x + self.vx * dt
  self.y = self.y + self.vy * dt
  if self.x > 800 or self.x < 0 then self.vx = -self.vx end
  if self.y > 600 or self.y < 0 then self.vy = -self.vy end
end

local entities = {}
for i = 0, 999 do
  entities[#entities + 1] = Entity.new(i % 800, i % 600, (i % 7) * 10.5, (i % 5) * 9.5)
end

for _ = 1, 4000 do
  for _, entity in ipairs(entities) do entity:update(0.016) end
end

print(math.floor(entities[11].x * 1000))
