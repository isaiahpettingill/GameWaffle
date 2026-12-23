import * as gw from "gamewaffle";

// @gw-config {"collections":{"types":{},"inventories":{"items":["Item"]},"arrays":{}}}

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
// @gw-cache {"version":1,"fingerprint":"2e74ee66","tree":{"events":{"init":[{"op":"inventory_append","inventory":"items","object_type":"Item"},{"op":"set","scope":"global","name":"score","value":{"call":"inventory.get","args":["items",1,"value"]}},{"op":"call","name":"Item.add","args":["items",1,4]},{"op":"set","scope":"global","name":"instance_result","value":{"call":"Item.read","args":["items",1]}},{"op":"set","scope":"global","name":"recursive_result","value":{"call":"Item.scale","args":["items",1,5]}},{"op":"for_range","name":"i","first":1,"last":3,"step":1,"body":[{"op":"change","scope":"global","name":"range_total","value":{"param":"i"}}]}]},"routines":{},"constants":{},"imports":["Item"],"collections":{"types":{},"inventories":{"items":["Item"]},"arrays":{}}}}
