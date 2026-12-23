use Item
inventory items: Item
on init
  inventory_append("items", "Item")
  global.score = inventory.get("items", 1, "value")
  Item.add("items", 1, 4)
  global.instance_result = Item.read("items", 1)
  global.recursive_result = Item.factorial("items", 1, 5)
  for i from 1 to 3
    change global.range_total by i
  end
end
