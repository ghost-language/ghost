local function B(x, y, z, vx, vy, vz, m)
  return {x = x, y = y, z = z, vx = vx, vy = vy, vz = vz, mass = m}
end
local D, M = 365.24, 39.47841760435743
local bodies = {
  B(0, 0, 0, 0, 0, 0, M),
  B(
    4.84143144246472090,
    -1.16032004402742839,
    -0.103622044471123109,
    0.00166007664274403694 * D,
    0.00769901118419740425 * D,
    -0.0000690460016972063023 * D,
    0.000954791938424326609 * M
  ),
  B(
    8.34336671824457987,
    4.12479856412430479,
    -0.403523417114151186,
    -0.00276742510726862411 * D,
    0.00499852801234917238 * D,
    0.0000230417297573763929 * D,
    0.000285885980666130812 * M
  ),
  B(
    12.8943695621391310,
    -15.1111514016986312,
    -0.223307578892655734,
    0.00296460137564761618 * D,
    0.00237847173959480950 * D,
    -0.0000296589568540237556 * D,
    0.0000436624404335156298 * M
  ),
  B(
    15.3796971148509165,
    -25.9193146099879641,
    0.179258772950371181,
    0.00268067772490389322 * D,
    0.00162824170038242295 * D,
    -0.0000951592254519715870 * D,
    0.0000515138902046611451 * M
  )
}
local sqrt = math.sqrt
local function advance(bodies, dt)
  local n = #bodies
  for i = 1, n do
    local a = bodies[i]
    for j = i + 1, n do
      local b = bodies[j]
      local dx, dy, dz = a.x - b.x, a.y - b.y, a.z - b.z
      local d = dx * dx + dy * dy + dz * dz
      local mag = dt / (d * sqrt(d))
      a.vx = a.vx - dx * b.mass * mag
      a.vy = a.vy - dy * b.mass * mag
      a.vz = a.vz - dz * b.mass * mag
      b.vx = b.vx + dx * a.mass * mag
      b.vy = b.vy + dy * a.mass * mag
      b.vz = b.vz + dz * a.mass * mag
    end
  end
  for i = 1, n do
    local b = bodies[i]
    b.x = b.x + dt * b.vx
    b.y = b.y + dt * b.vy
    b.z = b.z + dt * b.vz
  end
end
for i = 1, 200000 do
  advance(bodies, 0.01)
end
print(string.format("%d", math.floor(bodies[1].x * 1000000000)))
