local n, ins = 400, 0
for y = 0, n - 1 do
  for x = 0, n - 1 do
    local cr, ci, zr, zi, i = 2.0 * x / n - 1.5, 2.0 * y / n - 1.0, 0.0, 0.0, 0
    while i < 100 and zr * zr + zi * zi < 4.0 do
      local t = zr * zr - zi * zi + cr
      zi = 2.0 * zr * zi + ci
      zr = t
      i = i + 1
    end
    if i == 100 then
      ins = ins + 1
    end
  end
end
print(ins)
