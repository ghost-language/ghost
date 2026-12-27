local Particle = {}
Particle.__index = Particle

function Particle.new(x, y, vx, vy, life)
  return setmetatable({ x = x, y = y, vx = vx, vy = vy, life = life }, Particle)
end

function Particle:update()
  self.vy = self.vy + 1
  self.x = self.x + self.vx
  self.y = self.y + self.vy
  self.life = self.life - 1
end

local seed = 1
local function random(limit)
  seed = (seed * 1103 + 12345) % 65536
  return seed % limit
end

local particles, checksum = {}, 0

for _ = 1, 6000 do
  for _ = 1, 25 do
    local vx = random(9) - 4
    local vy = 0 - random(20)
    particles[#particles + 1] = Particle.new(400, 300, vx, vy, 30 + random(20))
  end

  local alive = {}
  for _, particle in ipairs(particles) do
    particle:update()
    if particle.life > 0 then alive[#alive + 1] = particle end
  end
  particles = alive

  for _, particle in ipairs(particles) do
    checksum = math.fmod(checksum + particle.x + particle.y, 1000003)
  end
end

print(#particles .. " " .. checksum)
