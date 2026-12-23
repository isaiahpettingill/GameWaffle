object Item
  value: integer = 3
  label: string = "ready"
end

proc add(__gw_inventory: string, __gw_self, n)
  inventory_set("Item", __gw_self, "value", (inventory.get("Item", __gw_self, "value") + n))
end

def read(__gw_inventory: string, __gw_self)
  return inventory.get("Item", __gw_self, "value")
end
