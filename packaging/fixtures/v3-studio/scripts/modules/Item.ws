object Item
  value: integer = 3
  label: string = "ready"
end

proc add(__gw_inventory: string, __gw_self, n)
  inventory_set("Item", __gw_self, "value", (inventory.get("Item", __gw_self, "value") + n))
end

def read(__gw_inventory: string, __gw_self): integer
  let value = inventory.get("Item", __gw_self, "value")
  if value < 0 then
    return 0
  end
  return value
end

def factorial(__gw_inventory: string, __gw_self, n): integer
  if n <= 1 then
    return 1
  end
  return (n * factorial(__gw_inventory, __gw_self, (n - 1)))
end
