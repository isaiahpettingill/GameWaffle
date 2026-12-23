export class Item {
 value:i64=3;
 label:string="ready";
 add(n:i64):void {this.value += n;}
 read=():i64=>this.value;
 scale=(n:i64):i64=>this.value*n;
}
// @gw-config {}
// @gw-cache {"version":1,"fingerprint":"f470ec70","tree":{"events":{},"routines":{"add":{"params":["__gw_inventory","__gw_self","n"],"paramTypes":["string","integer","integer"],"body":[{"op":"inventory_set","inventory":"Item","index":{"param":"__gw_self"},"property":"value","value":{"calc":"add","left":{"call":"inventory.get","args":["Item",{"param":"__gw_self"},"value"]},"right":{"param":"n"}}}]},"read":{"params":["__gw_inventory","__gw_self"],"paramTypes":["string","integer"],"returnType":"integer","result":{"call":"inventory.get","args":["Item",{"param":"__gw_self"},"value"]}},"scale":{"params":["__gw_inventory","__gw_self","n"],"paramTypes":["string","integer","integer"],"returnType":"integer","result":{"calc":"multiply","left":{"call":"inventory.get","args":["Item",{"param":"__gw_self"},"value"]},"right":{"param":"n"}}}},"constants":{},"imports":[],"collections":{"types":{"Item":{"value":{"type":"integer","default":3},"label":{"type":"string","default":"ready"}}},"inventories":{},"arrays":{}}}}
