local total = 0
for i = 0, 999999 do
  local score = string.format("Score: %d", i)
  local health = "HP " .. tostring(i % 100) .. "/100"
  total = total + #score + #health
end

print(total)
