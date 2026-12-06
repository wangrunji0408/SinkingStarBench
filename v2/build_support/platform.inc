/* Shared assembly uses these names for the fixed-address guest mappings. */
#ifdef __APPLE__
#define CNAME(name) _##name
#define STAR_GLUE .section __GLUE,__text,regular,pure_instructions
#define STAR_TEXT .section __GAME,__text,regular,pure_instructions
#define STAR_STOP .section __STOP,__text,regular,pure_instructions
#define STAR_BRIDGE .section __BRIDGE,__data
#define STAR_DATA .section __GDATA,__data
#define STAR_MEMORY .zerofill __WORLD,__bss,Lworld,0x1fc000,12 ; .zerofill __HEAP,__bss,Lheap,Lheap_size,12
#define STAR_STACK_NOTE
#else
#define CNAME(name) name
#define STAR_GLUE .section .star_glue,"ax",@progbits
#define STAR_TEXT .section .star_text,"ax",@progbits
#define STAR_STOP .section .star_stop,"ax",@progbits
#define STAR_BRIDGE .section .star_bridge,"aw",@progbits
#define STAR_DATA .section .star_data,"aw",@progbits
#define STAR_MEMORY .section .star_world,"aw",@nobits ; .p2align 12 ; Lworld: .zero 0x1fc000 ; .section .star_heap,"aw",@nobits ; .p2align 12 ; Lheap: .zero Lheap_size
#define STAR_STACK_NOTE .section .note.GNU-stack,"",@progbits
#endif
