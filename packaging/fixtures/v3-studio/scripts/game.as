import * as gw from "gamewaffle";


import { Item } from "./Item";

export function on_init(): void {
  gw.inventory_append("items", "Item");
  gw.set_global("score", gw.query_inventory__get("items", 1, "value"));
  Item.add("items", 1, 4);
  gw.set_global("instance_result", Item.read("items", 1));
  gw.set_global("recursive_result", Item.scale("items", 1, 5));
  for (const i of gw.range(1, 3, 1)) {
    gw.change_global("range_total", i);
  }
}
