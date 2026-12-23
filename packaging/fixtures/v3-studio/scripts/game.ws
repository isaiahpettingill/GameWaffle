inventory items: Item
on init
  inventory_append("items", "Item")
  global.score = inventory.get("items", 1, "value")
  for i from 1 to 3
    change global.range_total by i
  end
end
