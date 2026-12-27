local total = 0
for i = 0, 9999999 do
  total = total + math.sin(i * 0.01)
end

print(math.floor(total * 1000))
