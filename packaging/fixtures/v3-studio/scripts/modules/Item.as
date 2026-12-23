export class Item {
 value:i64=3;
 label:string="ready";
 add(n:i64):void {this.value += n;}
 read=():i64=>this.value;
 scale=(n:i64):i64=>this.value*n;
}
