local circles = {}
for i = 0, 249 do
  circles[i + 1] = { x = (i * 37) % 800, y = (i * 91) % 600, radius = 5 + i % 10 }
end

local hits = 0
for _ = 1, 200 do
  for i = 1, #circles do
    local a = circles[i]
    a.x = (a.x + 3) % 800
    for j = i + 1, #circles do
      local b = circles[j]
      local dx = a.x - b.x
      local dy = a.y - b.y
      local reach = a.radius + b.radius
      if dx * dx + dy * dy < reach * reach then hits = hits + 1 end
    end
  end
end

print(hits)
