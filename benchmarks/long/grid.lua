local width, height, tiles = 200, 200, {}
for i = 0, width * height - 1 do tiles[i + 1] = i % 3 end

local walls = 0
for _ = 1, 300 do
  for y = 0, height - 1 do
    for x = 0, width - 1 do
      if tiles[y * width + x + 1] == 1 then walls = walls + 1 end
    end
  end
end

print(walls)
